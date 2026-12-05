//! 语音：移植 Electron 版 src/main/tts.js
//! - 小米 MiMo TTS（OpenAI 兼容 /v1/chat/completions），三种模式 clone / preset / design
//!   - clone：一次性请求，回 base64 mp3（实测 SSE 也只回一个大块，流式没收益）
//!   - preset / design：前台台词走 SSE 流式 pcm16，收到第一块就开始播（audio::stream_open 句柄），收完存成 wav 缓存
//!   - 预热、设置窗口试听：一律一次性 mp3
//! - 延迟追踪：HAKIMI_TRACE=1 时每句记「查缓存 → 发请求 → 首字节 → 首块音频/收完 → 首音播出」（见 [`latency::lat`]）
//! - 内置台词：assets/voice/lines/<sha1(text) 前16位>.ogg（只在 clone 模式用，crate::assets::get 读）
//! - tts-cache：每句存一份，两个键（台词+情绪、只按台词）用硬链接指向同一个文件；按修改时间淘汰，最多 400 句 / 40MB
//! - 同一时间只发一个请求；新台词来了旧的立刻回 None；429 冷却 10 秒指数退避至 60 秒；5xx/网络错误/超时重试一次
//! - 预热：后台慢慢合成固定台词，前台说话时让路
#![allow(dead_code)]

mod cache;
mod latency;
mod mimo;
mod sovits;
mod stream;

#[allow(unused_imports)]
pub use cache::{bundled, bundled_playable, cache_key, read_cache, start_maintenance, text_key};
#[cfg(test)]
use cache::audio_ext;
use cache::write_cache;
pub use latency::{lat_link, lat_sound};
use latency::{lat, redact};
pub use mimo::build_body;
#[cfg(test)]
use mimo::{build_body_with, ref_voice};
use mimo::{request_once, request_once_lat};
#[allow(unused_imports)]
pub use sovits::sovits_body;
#[cfg(test)]
use sovits::sovits_url;
use sovits::{SOVITS_TIMEOUT, sovits_request};
pub use stream::pcm16_wav;
use stream::request_stream;

use crate::core::config::TtsConfig;
use crate::types::{AppEvent, Audio, EventSender, SpeakKind, VoiceMood};
use base64::Engine;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub const API: &str = "https://api.xiaomimimo.com/v1/chat/completions";
/// 每句存两份：按「台词+情绪」和只按台词（换了情绪也能秒播）
/// tts-cache 最多存多少句（每句两个键、一份文件）
pub const MAX_CACHE: usize = 400;
/// 让 MiMo 直接回 mp3：同一句 wav ~250KB → mp3 ~30–40KB，下载和缓存都小 6–8 倍，rodio 能直接解
const AUDIO_FORMAT: &str = "mp3";
/// tts-cache 总大小上限（字节）
pub const MAX_CACHE_BYTES: u64 = 40 * 1024 * 1024;
/// 缓存文件扩展名：新写的按内容判断（mp3 / wav），读的时候两种都认
const CACHE_EXTS: [&str; 2] = ["mp3", "wav"];
/// 一次性清理旧版遗留 .wav 缓存的标记文件
const WAV_MIGRATION_MARKER: &str = ".wav-migrated-v1";
/// 预热最多多少条（main.js 里 items.slice(0, 300)）
pub const MAX_PREWARM: usize = 300;
const COOLDOWN_BASE_SECS: u64 = 10;
const COOLDOWN_MAX_SECS: u64 = 60;
/// MiMo 流式 pcm16 的采样率（单声道 16 位）
pub const STREAM_RATE: u32 = 24_000;
/// 流式请求整次的超时（秒）。长句 ~10 秒音频实测 3 秒收完
const STREAM_TIMEOUT: u64 = 30;
/// 试听用的一句（内置录音里也有，没填 Key 时 clone 模式直接放内置的）
pub const SAMPLE: &str = "喵？找哈基米有事吗～";

/// 连续 429 限流指数退避：10s → 20s → 40s → 60s 上限
fn cooldown_for_streak(streak: u32) -> Duration {
    let shift = streak.saturating_sub(1).min(4);
    Duration::from_secs((COOLDOWN_BASE_SECS.saturating_mul(1u64 << shift)).min(COOLDOWN_MAX_SECS))
}

/// 状态 → 情绪标签（MiMo 支持在文本开头写 (风格)）
pub fn mood_tag(m: VoiceMood) -> &'static str {
    match m {
        VoiceMood::Happy => "开心 俏皮",
        VoiceMood::Sad => "委屈",
        VoiceMood::Hungry => "撒娇 委屈",
        VoiceMood::Sleepy => "慵懒 疲惫",
        VoiceMood::Mad => "生气 撒娇",
        VoiceMood::Think => "俏皮",
        VoiceMood::Calm => "温柔",
    }
}

/// 原版 clean()：去 emoji、合并波浪号、trim、截到 300 个 UTF-16 单位
pub fn clean(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    let mut last_tilde = false;
    for c in text.chars() {
        let cp = c as u32;
        if (0x1F000..=0x1FAFF).contains(&cp) || (0x2600..=0x27BF).contains(&cp) || cp == 0xFE0F {
            continue;
        }
        if c == '～' || c == '~' {
            if !last_tilde {
                s.push('～');
            }
            last_tilde = true;
            continue;
        }
        last_tilde = false;
        s.push(c);
    }
    let s = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let mut out = String::new();
    let mut units = 0;
    for c in s.chars() {
        units += c.len_utf16();
        if units > 300 {
            break;
        }
        out.push(c);
    }
    out
}

/// 至少有一个汉字/字母/数字才念（原版 /[\u4e00-\u9fa5A-Za-z0-9]/）
fn speakable(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_alphanumeric() || ('\u{4e00}'..='\u{9fa5}').contains(&c))
}

fn sha1_hex(s: &str) -> String {
    sha1_smol::Sha1::from(s.as_bytes()).digest().to_string()
}

fn mood_key(m: Option<VoiceMood>) -> &'static str {
    m.map(VoiceMood::key).unwrap_or("")
}

struct Fail {
    retry: bool,
    msg: String,
}

// ------------------------------------------------------------------ 调度

struct Job {
    seq: u64,
    token: u64,
    t: TtsConfig,
    text: String,
    mood: Option<VoiceMood>,
}

struct State {
    next_seq: u64,
    /// 最近一次「打断式」说话/停止的序号；正在流式接收的请求若 seq <= abort_seq 则立刻掐断
    abort_seq: u64,
    /// 还没回复的前台请求 (seq, token, tx)；保证每个 token 恰好回一次
    pending: Vec<(u64, u64, EventSender)>,
    /// 等着发的前台请求（只留最新一条）
    fg: Option<Job>,
    cooldown_until: Option<Instant>,
    rate_limit_streak: u32,
    last_fg: Option<Instant>,
    warm: VecDeque<(String, Option<VoiceMood>)>,
    /// 下一次预热的时间；None = 预热没在跑
    warm_at: Option<Instant>,
    worker: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    next_seq: 0,
    abort_seq: 0,
    pending: Vec::new(),
    fg: None,
    cooldown_until: None,
    rate_limit_streak: 0,
    last_fg: None,
    warm: VecDeque::new(),
    warm_at: None,
    worker: false,
});
static WAKE: Condvar = Condvar::new();

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// 回复一个前台请求（已经回过的忽略）
fn answer(seq: u64, audio: Option<Vec<u8>>) {
    let hit = {
        let mut st = state();
        st.pending.iter().position(|p| p.0 == seq).map(|i| st.pending.remove(i))
    };
    if let Some((_, token, tx)) = hit {
        tx.send(AppEvent::Speech { token, audio: audio.map(Audio) });
    }
}

fn is_pending(seq: u64) -> bool {
    state().pending.iter().any(|p| p.0 == seq)
}

fn record_429() -> u64 {
    let mut st = state();
    st.rate_limit_streak = st.rate_limit_streak.saturating_add(1);
    let wait = cooldown_for_streak(st.rate_limit_streak);
    st.cooldown_until = Some(Instant::now() + wait);
    wait.as_secs()
}

fn clear_429_streak() {
    let mut st = state();
    st.rate_limit_streak = 0;
}

fn in_cooldown(st: &State) -> bool {
    st.cooldown_until.is_some_and(|t| Instant::now() < t)
}

/// 主动取消当前正在排队或流式接收的前台语音请求（stop_voice / 关掉语音时调）
pub fn cancel_active() {
    let old = {
        let mut st = state();
        st.next_seq += 1;
        st.abort_seq = st.next_seq;
        st.fg = None;
        std::mem::take(&mut st.pending)
    };
    for (_, tok, otx) in old {
        otx.send(AppEvent::Speech { token: tok, audio: None });
    }
}

/// 合成/取缓存，完成后 tx.send(AppEvent::Speech { token, audio })。
/// 根据 config.tts 判断：enabled=false / speak=off / speak=chat 且 kind=Line → audio=None。
/// 新请求来了要掐掉旧的在途请求（旧的回 None）。
pub fn speak(tx: &EventSender, token: u64, text: String, mood: Option<VoiceMood>, kind: SpeakKind) {
    speak_inner(tx, token, text, mood, kind, false);
}

/// 语音回答（ChatVoice）在上一句正在播时预合成下一句：排进 fg 队列，但不掐断正在流式收尾的上一句
pub fn speak_prefetch(tx: &EventSender, token: u64, text: String, mood: Option<VoiceMood>, kind: SpeakKind) {
    speak_inner(tx, token, text, mood, kind, true);
}

fn speak_inner(tx: &EventSender, token: u64, text: String, mood: Option<VoiceMood>, kind: SpeakKind, prefetch: bool) {
    let t = crate::core::skin::effective_tts(crate::core::config::get().tts.clone());
    lat::begin(token);
    let (seq, old) = {
        let mut st = state();
        st.next_seq += 1;
        let seq = st.next_seq;
        if !prefetch {
            st.abort_seq = seq;
        }
        let old = std::mem::take(&mut st.pending);
        st.fg = None;
        st.pending.push((seq, token, tx.clone()));
        (seq, old)
    };
    for (_, tok, otx) in old {
        otx.send(AppEvent::Speech { token: tok, audio: None });
    }

    if !t.enabled || t.muted || t.voice_vol() <= 0.0 || t.speak == "off" || (t.speak == "chat" && kind != SpeakKind::Chat) {
        answer(seq, None);
        return;
    }
    let spawned = std::thread::Builder::new().name("hakimi-tts-lookup".into()).spawn(move || {
        let text = clean(&text);
        if text.is_empty() || !speakable(&text) {
            return answer(seq, None);
        }
        if let Some(a) = read_cache(&t, &text, mood) {
            lat::mark(token, "cache hit");
            return answer(seq, Some(a));
        }
        if !online_ok(&t) {
            return answer(seq, None);
        }
        let mut st = state();
        if in_cooldown(&st) {
            drop(st);
            crate::core::log::trace("tts skipped: cooling down after 429");
            return answer(seq, None);
        }
        if !st.pending.iter().any(|p| p.0 == seq) {
            return;
        }
        lat::mark(token, "cache miss, queued");
        st.fg = Some(Job { seq, token, t, text, mood });
        ensure_worker(&mut st);
        drop(st);
        WAKE.notify_all();
    });
    if spawned.is_err() {
        answer(seq, None);
    }
}

/// 插队预合成（快到点的备忘提醒这类马上要用的话）：放到预合成队列最前面，半秒后开始
pub fn prewarm_now(items: Vec<(String, Option<VoiceMood>)>) {
    let mut st = state();
    for it in items.into_iter().rev() {
        if !st.warm.iter().any(|w| *w == it) {
            st.warm.push_front(it);
        }
    }
    st.warm.truncate(MAX_PREWARM);
    let soon = Instant::now() + Duration::from_millis(500);
    st.warm_at = Some(st.warm_at.map_or(soon, |a| a.min(soon)));
    ensure_worker(&mut st);
    drop(st);
    WAKE.notify_all();
}

/// 后台慢慢预合成固定台词（最多 300 条），前台说话时让路
pub fn prewarm(items: Vec<(String, Option<VoiceMood>)>) {
    let mut st = state();
    st.warm = items.into_iter().take(MAX_PREWARM).collect();
    if st.warm_at.is_none() {
        st.warm_at = Some(Instant::now() + Duration::from_secs(15));
    }
    ensure_worker(&mut st);
    drop(st);
    WAKE.notify_all();
}

fn ensure_worker(st: &mut State) {
    if st.worker {
        return;
    }
    if std::thread::Builder::new().name("hakimi-tts".into()).spawn(worker).is_ok() {
        st.worker = true;
    }
}

enum Work {
    Fg(Job),
    Warm(TtsConfig, String, Option<VoiceMood>, Option<Instant>),
}

fn worker() {
    loop {
        let work = {
            let mut st = state();
            loop {
                if let Some(job) = st.fg.take() {
                    st.last_fg = Some(Instant::now());
                    break Work::Fg(job);
                }
                let now = Instant::now();
                match st.warm_at {
                    Some(at) if now >= at => {
                        // 在锁外读配置，避免持有 STATE 锁期间触发磁盘 I/O
                        drop(st);
                        let cfg = crate::core::config::get();
                        let t = crate::core::skin::effective_tts(cfg.tts.clone());
                        st = state();
                        if let Some(job) = st.fg.take() {
                            st.last_fg = Some(Instant::now());
                            break Work::Fg(job);
                        }
                        // 本机 GPT-SoVITS 合成慢且占本地 GPU/CPU，不做百句后台预热；设了每日粮食上限时也别在后台悄悄扣额度
                        let warm_ok = t.enabled && !t.muted && online_ok(&t) && t.speak != "off" && t.mode != "sovits" && cfg.daily_food_cap == 0;
                        if !warm_ok || st.warm.is_empty() {
                            st.warm_at = None;
                            continue;
                        }
                        let now = Instant::now();
                        // 前台刚念过话（3 秒内）、正在冷却时先让路
                        let mut until = now;
                        if let Some(c) = st.cooldown_until {
                            until = until.max(c);
                        }
                        if let Some(l) = st.last_fg {
                            until = until.max(l + Duration::from_secs(3));
                        }
                        if until > now {
                            st.warm_at = Some(until + Duration::from_millis(500));
                            continue;
                        }
                        let (text, mood) = st.warm.pop_front().unwrap_or_default();
                        let prev_at = st.warm_at;
                        break Work::Warm(t, text, mood, prev_at);
                    }
                    Some(at) => {
                        st = WAKE.wait_timeout(st, at - now).unwrap_or_else(|e| e.into_inner()).0;
                    }
                    None => {
                        st = WAKE.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                }
            }
        };
        match work {
            Work::Fg(job) => run_fg(job),
            Work::Warm(t, raw, mood, prev_at) => {
                let text = clean(&raw);
                let next = if !text.is_empty() && speakable(&text) && read_cache(&t, &text, mood).is_none() {
                    let _ = request_once(&t, &text, mood, 25);
                    Duration::from_secs(6)
                } else {
                    Duration::from_millis(50)
                };
                let mut st = state();
                // 如果期间 prewarm_now() 插入了更紧急的时间，别覆盖它
                if st.warm_at == prev_at && st.warm_at.is_some() {
                    st.warm_at = Some(Instant::now() + next);
                }
            }
        }
    }
}

/// clone 一次性请求第一次的超时（秒），按字数给
pub fn first_timeout(text: &str) -> u64 {
    (6 + text.chars().count() as u64 * 15 / 100).clamp(8, 20)
}

/// 现在能不能在线合成：要有办法合成（MiMo 要 Key），且 MiMo 今天没吃到上限（本机 GPT-SoVITS 不受限）
pub fn online_ok(t: &TtsConfig) -> bool {
    t.can_synth() && (t.mode == "sovits" || !crate::core::usage::over_cap())
}

/// 这个模式的前台台词走不走流式
pub fn streams(t: &TtsConfig) -> bool {
    matches!(t.mode.as_str(), "preset" | "design")
}

fn run_fg(job: Job) {
    let mut result = Err(Fail { retry: false, msg: "superseded".into() });
    let stream = streams(&job.t);
    for attempt in 0..2 {
        if !is_pending(job.seq) {
            break;
        }
        lat::mark(job.token, if attempt == 0 { "send" } else { "retry" });
        result = if stream {
            request_stream(&job, attempt)
        } else {
            let secs = if job.t.mode == "sovits" {
                SOVITS_TIMEOUT
            } else if attempt == 0 {
                first_timeout(&job.text)
            } else {
                25
            };
            request_once_lat(&job.t, &job.text, job.mood, secs, job.token)
        };
        match &result {
            Err(f) if f.retry => continue,
            _ => break,
        }
    }
    {
        let mut st = state();
        st.last_fg = Some(Instant::now());
    }
    match result {
        Ok(Some(wav)) => {
            crate::core::log::trace(&format!("voice online {} ({} B)", job.text, wav.len()));
            answer(job.seq, Some(wav))
        }
        // 流式：已经在首块时回复过了
        Ok(None) => crate::core::log::trace(&format!("voice stream done {}", job.text)),
        Err(f) => {
            if is_pending(job.seq) && f.msg != "superseded" {
                crate::core::log::log_error_dedup("tts error", &f.msg, &[&job.t.api_key]);
            }
            answer(job.seq, None);
        }
    }
}

/// 用设置窗口里还没保存的语音设置合成一句（阻塞，后台线程调）。失败返回中文原因（不含 Key）
pub fn synth_test(t: &TtsConfig, text: &str) -> Result<Vec<u8>, String> {
    if t.mode == "sovits" {
        return sovits_request(t, &clean(text), SOVITS_TIMEOUT).map_err(|f| {
            if f.msg == "timeout" {
                "本机 GPT-SoVITS 太慢没回话（超过 60 秒）".into()
            } else if f.msg.starts_with("HTTP ") {
                let s: String = f.msg.chars().take(80).collect();
                format!("GPT-SoVITS 合成失败：{s}")
            } else if f.msg.contains("not audio") {
                "地址上的服务回的不是声音：确认开的是 GPT-SoVITS 的 api_v2.py".into()
            } else {
                "连不上本机 GPT-SoVITS：先运行 python api_v2.py（默认端口 9880）".into()
            }
        });
    }
    if t.api_key.trim().is_empty() {
        return Err("还没填 MiMo Key".into());
    }
    let mut t = t.clone();
    t.api_key = t.api_key.trim().to_string();
    request_once(&t, &clean(text), None, 25).map_err(|f| {
        let m = redact(&f.msg, &t.api_key);
        if m.contains("HTTP 401") || m.contains("HTTP 403") {
            "MiMo Key 不对或已失效".into()
        } else if m.contains("429") {
            "请求太频繁（限流），过 10 秒再试".into()
        } else if m == "timeout" {
            "连接超时，检查一下网络".into()
        } else if m.starts_with("HTTP ") {
            let s: String = m.chars().take(80).collect();
            format!("合成失败：{s}")
        } else {
            "连不上 MiMo 服务器，检查一下网络".into()
        }
    })
}

#[cfg(test)]
pub(crate) mod tests_support {
    /// 0.1 秒 24kHz 单声道静音 wav（MiMo 默认返回的格式）
    pub fn tiny_wav() -> Vec<u8> {
        let n: u32 = 2400;
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + n * 2).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&24_000u32.to_le_bytes());
        v.extend_from_slice(&48_000u32.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(n * 2).to_le_bytes());
        v.resize(v.len() + n as usize * 2, 0);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_text() {
        assert_eq!(clean("  你好😺～～~喵❤️  "), "你好～喵");
        assert_eq!(clean("a~~b"), "a～b");
        assert_eq!(clean(&"喵".repeat(400)).chars().count(), 300);
        assert!(!speakable("～！？"));
        assert!(speakable("喵"));
        assert!(speakable("ok"));
    }

    #[test]
    fn keys_match_electron() {
        let t = TtsConfig::default();
        // 与 Node crypto.createHash('sha1') 结果一致
        assert_eq!(cache_key(&t, "你好", Some(VoiceMood::Happy)), "829763512f6496c609ff0635be51f93d6cb31730");
        assert_eq!(text_key(&t, "你好"), "T783e6dcc5275504b2cdd82cf0981b0805e4c67f9");
        assert_eq!(&sha1_hex("喵？找哈基米有事吗～")[..16], "2b60dc85bb8a2964");
    }

    #[test]
    fn sovits_request_shape() {
        let mut t = TtsConfig { mode: "sovits".into(), ..TtsConfig::default() };
        assert!(t.can_synth());
        assert!(bundled(&t, SAMPLE).is_some(), "本机声线默认用内置录音");
        let b = sovits_body(&t, "你好呀", "C:/x/ref.mp3");
        assert_eq!(b["text"], "你好呀");
        assert_eq!(b["ref_audio_path"], "C:/x/ref.mp3");
        assert!(!b["prompt_text"].as_str().unwrap().is_empty(), "默认参考音频自动附带台词文本以兼容 v3/v4");
        assert_eq!(b["media_type"], "wav");
        assert_eq!(sovits_url(&t), "http://127.0.0.1:9880/tts");
        t.sovits_url = "127.0.0.1:9880".into();
        assert_eq!(sovits_url(&t), "http://127.0.0.1:9880/tts");
        t.sovits_url = "http://192.168.1.5:9880/tts/".into();
        assert_eq!(sovits_url(&t), "http://192.168.1.5:9880/tts");
        // 自定义 sovitsRef 不再强走内置哈基米录音，且缓存键与默认隔离
        let k_default = cache_key(&t, "你好", None);
        t.sovits_ref = "D:/custom/other.wav".into();
        assert!(bundled(&t, SAMPLE).is_none());
        assert_ne!(cache_key(&t, "你好", None), k_default);
        t.mode = "preset".into();
        assert!(!t.can_synth());
    }

    /// 假的本机 GPT-SoVITS：回一段 wav，走真网络
    #[test]
    fn sovits_end_to_end() {
        use std::io::Write;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let wav = pcm16_wav(16000, &vec![0u8; 3200]);
        let body = wav.clone();
        std::thread::spawn(move || {
            let Ok((mut s, _)) = l.accept() else { return };
            let _ = crate::services::net::read_http_request(&mut s);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        });
        let t = TtsConfig { mode: "sovits".into(), sovits_url: format!("http://127.0.0.1:{port}"), sovits_ref: "C:/ref.mp3".into(), ..TtsConfig::default() };
        assert!(sovits_request(&t, "喵", 10).ok() == Some(wav));
        // 没开服务：中文提示
        let t = TtsConfig { mode: "sovits".into(), sovits_url: "http://127.0.0.1:9".into(), sovits_ref: "C:/ref.mp3".into(), ..TtsConfig::default() };
        assert!(synth_test(&t, "喵").unwrap_err().contains("api_v2"));
    }

    #[test]
    fn bundled_lines_present() {
        let t = TtsConfig::default();
        let lines: Value = serde_json::from_slice(crate::assets::get("voice/lines.json").unwrap()).unwrap();
        let obj = lines.as_object().unwrap();
        let hits = obj.keys().filter(|k| bundled(&t, &clean(k)).is_some()).count();
        assert_eq!(hits, obj.len(), "every lines.json entry must have a matching .ogg");
        assert!(hits >= 370, "only {hits} bundled lines");
        // 校验全部内置台词 .ogg 均能正常解码
        for k in obj.keys() {
            let bytes = bundled(&t, &clean(k)).expect(k);
            assert!(crate::services::audio::can_decode(bytes), "cannot decode {k}");
        }
        let mut preset = t.clone();
        preset.mode = "preset".into();
        assert!(bundled(&preset, "喵？找哈基米有事吗～").is_none());
    }

    #[test]
    fn bodies() {
        let mut t = TtsConfig::default();
        let b = build_body_with(&t, "你好", Some(VoiceMood::Happy), || Some("data:x".into()));
        assert_eq!(b["model"], "mimo-v2.5-tts-voiceclone");
        assert_eq!(b["messages"][1]["content"], "(开心 俏皮)你好");
        assert_eq!(b["audio"]["voice"], "data:x");
        let b = build_body_with(&t, "（小声）你好", Some(VoiceMood::Sad), || None);
        assert_eq!(b["model"], "mimo-v2.5-tts");
        assert_eq!(b["messages"][1]["content"], "（小声）你好");
        t.mode = "design".into();
        let b = build_body_with(&t, "你好", None, || None);
        assert_eq!(b["model"], "mimo-v2.5-tts-voicedesign");
        assert_eq!(b["messages"][0]["content"], t.style.as_str());
        assert!(b["audio"].get("voice").is_none());
        assert!(ref_voice().is_some_and(|s| s.starts_with("data:audio/mpeg;base64,") && s.len() < 100_000));
    }
}

/// 真联网测延迟：`HAKIMI_LIVE=1 cargo test --release -- --ignored live_latency --nocapture`。
#[cfg(test)]
mod live_tests {
    use super::*;
    use crate::types::{Audio, EventSender};
    use std::sync::mpsc::{Receiver, channel};

    fn cfg() -> Option<TtsConfig> {
        let path = std::env::var_os(crate::core::paths::DATA_DIR_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("hakimi-pet")))?
            .join("config.json");
        let text = std::fs::read_to_string(path).ok()?;
        let t = crate::core::config::parse(&text).tts;
        (!t.api_key.trim().is_empty()).then_some(t)
    }

    fn first_sound(token: u64, a: Vec<u8>) -> u128 {
        crate::services::audio::stop();
        let w = Instant::now();
        while (crate::services::audio::level() > 0.0 || crate::services::audio::is_playing()) && w.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let t0 = Instant::now();
        crate::services::audio::play(token, Audio(a), 0.0);
        while t0.elapsed() < Duration::from_secs(15) {
            if crate::services::audio::level() > 0.0005 {
                return t0.elapsed().as_millis();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        u128::MAX
    }

    fn nonce() -> String {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() % 1000)
            .unwrap_or(0);
        format!("第{n}次")
    }

    fn fg(t: &TtsConfig, text: &str, token: u64, rx: &Receiver<AppEvent>, tx: &EventSender) -> (u128, u128, u128) {
        let seq = 1_000_000 + token;
        state().pending.push((seq, token, tx.clone()));
        let job = Job { seq, token, t: t.clone(), text: text.to_string(), mood: Some(VoiceMood::Happy) };
        let t0 = Instant::now();
        let h = std::thread::spawn(move || run_fg(job));
        let audio = loop {
            match rx.recv_timeout(Duration::from_secs(40)) {
                Ok(AppEvent::Speech { token: k, audio }) if k == token => break audio,
                Ok(_) => continue,
                Err(_) => break None,
            }
        };
        let got = t0.elapsed().as_millis();
        let Some(a) = audio else { return (got, u128::MAX, t0.elapsed().as_millis()) };
        let fs = first_sound(token, a.0);
        let _ = h.join();
        (got, got + fs, t0.elapsed().as_millis())
    }

    #[test]
    #[ignore = "requires HAKIMI_LIVE=1, valid MiMo API key, internet, and audio device"]
    fn live_latency() {
        if std::env::var_os("HAKIMI_LIVE").is_none() {
            return;
        }
        let Some(base) = cfg() else { return println!("no MiMo key, skipped") };
        let (etx, rx) = channel();
        let etx = std::sync::Mutex::new(etx);
        let tx = EventSender::new(move |ev| {
            let _ = etx.lock().unwrap().send(ev);
        });
        crate::services::audio::init(tx.clone());
        let reply = "今天天气很好喵，阳光暖洋洋的，晒得哈基米都想打滚了！我们一起出去散散步吧，顺便买点小鱼干～记得带伞哦，下午可能会下雨，别淋湿了喵。";
        let mut tok = 100u64;
        let mut next = || {
            tok += 1;
            tok
        };

        let mut clone = base.clone();
        clone.mode = "clone".into();
        for _ in 0..3 {
            let t0 = Instant::now();
            let a = read_cache(&clone, SAMPLE, None).expect("bundled line");
            let read = t0.elapsed().as_millis();
            let fs = first_sound(next(), a);
            println!("cache hit: read {read}ms, first sound {}ms", read + fs);
            std::thread::sleep(Duration::from_millis(2500));
        }
        let first = "今天天气很好喵，阳光暖洋洋的，晒得哈基米都想打滚了！";
        for _ in 0..3 {
            let (got, fs, _) = fg(&clone, &format!("{}{reply}", nonce()), next(), &rx, &tx);
            println!("clone whole reply ({} chars): audio {got}ms, first sound {fs}ms", reply.chars().count());
            let (got, fs, _) = fg(&clone, &format!("{}{first}", nonce()), next(), &rx, &tx);
            println!("clone first chunk ({} chars): audio {got}ms, first sound {fs}ms", first.chars().count() + 4);
        }
        let mut preset = base.clone();
        preset.mode = "preset".into();
        for text in ["喵～今天也要开开心心的哦！", reply] {
            for _ in 0..2 {
                let k = next();
                let t0 = Instant::now();
                let a = request_once(&preset, &format!("{}{text}", nonce()), Some(VoiceMood::Happy), 25).ok();
                let got = t0.elapsed().as_millis();
                let fs = a.map(|a| got + first_sound(k, a)).unwrap_or(u128::MAX);
                println!("preset mp3 one-shot ({} chars): audio {got}ms, first sound {fs}ms", text.chars().count());
                let (got, fs, all) = fg(&preset, &format!("{}{text}", nonce()), next(), &rx, &tx);
                println!("preset pcm16 stream ({} chars): first chunk {got}ms, first sound {fs}ms, all received {all}ms", text.chars().count());
            }
        }
        crate::services::audio::stop();
    }
}
