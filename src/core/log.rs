//! 追加写 hakimi.log：`[2026-11-20T03:04:05.678Z] msg`（和原版 main.js log() 同格式，UTC ISO 时间）。
//! 文件超过 MAX_BYTES 时改名为 hakimi.log.old（覆盖旧的）再从头写，最多占 2×MAX_BYTES。
//! 注意：调用方别把 API Key 之类的敏感信息拼进 msg。
use std::collections::HashMap;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 单个日志文件上限
pub const MAX_BYTES: u64 = 1024 * 1024;
/// 错误日志单条截断长度（字符数）
pub const ERROR_MAX_CHARS: usize = 200;
/// 相同错误去重时间窗
const DEDUP_WINDOW: Duration = Duration::from_secs(60);
const DEDUP_MAX_KEYS: usize = 64;

struct Sink {
    path: PathBuf,
    file: File,
    bytes: u64,
}

static SINK: Mutex<Option<Sink>> = Mutex::new(None);

fn open_sink(path: PathBuf) -> Option<Sink> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if len >= MAX_BYTES {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
        len = 0;
    }
    let file = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
    Some(Sink { path, file, bytes: len })
}

pub fn log(msg: &str) {
    let line = format!("[{}] {msg}\n", iso_now());
    {
        let mut g = SINK.lock().unwrap_or_else(|e| e.into_inner());
        let path = super::paths::log_file();
        if g.as_ref().is_some_and(|s| s.path != path || s.bytes >= MAX_BYTES) {
            *g = None;
        }
        if g.is_none() {
            *g = open_sink(path.clone());
        }
        if let Some(s) = g.as_mut() {
            if s.file.write_all(line.as_bytes()).is_ok() {
                s.bytes = s.bytes.saturating_add(line.len() as u64);
            } else {
                *g = open_sink(path);
                if let Some(s) = g.as_mut()
                    && s.file.write_all(line.as_bytes()).is_ok()
                {
                    s.bytes = s.bytes.saturating_add(line.len() as u64);
                }
            }
        }
    }
    #[cfg(debug_assertions)]
    eprintln!("{msg}");
}

/// 把多行 HTTP/JSON 错误压成单行、过滤所有传入 Key、截断到 `max_chars` 字（超出附 `…`）
pub fn sanitize_error(msg: &str, keys: &[&str], max_chars: usize) -> String {
    let mut s = msg.to_string();
    for &k in keys {
        let k = k.trim();
        if k.len() >= 6 {
            s = s.replace(k, "***");
        }
    }
    let mut single = String::with_capacity(s.len().min(max_chars.saturating_mul(4)));
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                single.push(' ');
                prev_space = true;
            }
        } else {
            single.push(ch);
            prev_space = false;
        }
    }
    if single.ends_with(' ') {
        single.pop();
    }
    if max_chars == 0 {
        return String::new();
    }
    let mut chars = single.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

struct DedupEntry {
    first_at: Instant,
    suppressed: u32,
}

#[derive(Default)]
struct Deduper {
    entries: HashMap<String, DedupEntry>,
}

impl Deduper {
    fn drain_expired(&mut self, now: Instant) -> Vec<String> {
        let mut out = Vec::new();
        let expired: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, e)| now.saturating_duration_since(e.first_at) >= DEDUP_WINDOW)
            .map(|(k, _)| k.clone())
            .collect();
        for k in expired {
            if let Some(e) = self.entries.remove(&k)
                && e.suppressed > 0
            {
                out.push(format!("{k}（过去 1 分钟内重复 {} 次）", e.suppressed));
            }
        }
        out
    }

    fn record(&mut self, now: Instant, line: String) -> Vec<String> {
        let mut out = self.drain_expired(now);
        if let Some(e) = self.entries.get_mut(&line) {
            e.suppressed = e.suppressed.saturating_add(1);
            return out;
        }
        if self.entries.len() >= DEDUP_MAX_KEYS
            && let Some(oldest) = self.entries.iter().min_by_key(|(_, e)| e.first_at).map(|(k, _)| k.clone())
            && let Some(e) = self.entries.remove(&oldest)
            && e.suppressed > 0
        {
            out.push(format!("{oldest}（过去 1 分钟内重复 {} 次）", e.suppressed));
        }
        self.entries.insert(line.clone(), DedupEntry { first_at: now, suppressed: 0 });
        out.push(line);
        out
    }

    fn flush_all(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for (k, e) in self.entries.drain() {
            if e.suppressed > 0 {
                out.push(format!("{k}（过去 1 分钟内重复 {} 次）", e.suppressed));
            }
        }
        out
    }
}

static DEDUP: Mutex<Option<Deduper>> = Mutex::new(None);

/// 记录经过单行压缩、200 字截断、Key 脱敏及 1 分钟同类去重计数的错误日志
pub fn log_error_dedup(prefix: &str, msg: &str, keys: &[&str]) {
    let clean = sanitize_error(msg, keys, ERROR_MAX_CHARS);
    let line = if prefix.trim().is_empty() { clean } else { format!("{} {clean}", prefix.trim()) };
    let lines = {
        let mut g = DEDUP.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(Deduper::default).record(Instant::now(), line)
    };
    for l in lines {
        log(&l);
    }
}

/// 退出前刷出尚未输出的同类错误重复计数
pub fn flush_dedup() {
    let lines = {
        let mut g = DEDUP.lock().unwrap_or_else(|e| e.into_inner());
        g.as_mut().map(Deduper::flush_all).unwrap_or_default()
    };
    for l in lines {
        log(&l);
    }
}

/// 调试追踪：设了环境变量 HAKIMI_TRACE=1 才写（念什么、声音从哪来、播放/停止/播完），平时不写
pub fn trace(msg: &str) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("HAKIMI_TRACE").is_some_and(|v| !v.is_empty() && v != "0")) {
        log(&format!("trace {msg}"));
    }
}

/// 当前 UTC 时间，`Date.prototype.toISOString()` 格式
pub fn iso_now() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    iso(ms)
}

/// 毫秒时间戳 → `YYYY-MM-DDTHH:MM:SS.mmmZ`
pub fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let milli = ms.rem_euclid(1000);
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    // Howard Hinnant 的 civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{milli:03}Z", sod / 3600, sod % 3600 / 60, sod % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn iso_format() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(super::iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(super::iso(1_763_600_000_123), "2025-11-20T00:53:20.123Z");
    }

    #[test]
    fn sanitize_error_collapses_multiline_redacts_key_and_truncates() {
        let raw = "{\n  \"error\": {\r\n    \"message\": \"invalid key sk-secret123456\"\n  }\n}";
        let clean = super::sanitize_error(raw, &["sk-secret123456"], 200);
        assert!(!clean.contains('\n') && !clean.contains('\r'));
        assert!(!clean.contains("sk-secret123456"));
        assert!(clean.contains("***"));

        let long = "啊".repeat(250);
        let cut = super::sanitize_error(&long, &[], 200);
        assert_eq!(cut.chars().count(), 201);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn deduper_suppresses_within_minute_and_emits_count_after_window() {
        use std::time::{Duration, Instant};
        let mut d = super::Deduper::default();
        let t0 = Instant::now();
        assert_eq!(d.record(t0, "tts error HTTP 429".into()), vec!["tts error HTTP 429"]);
        assert!(d.record(t0 + Duration::from_secs(5), "tts error HTTP 429".into()).is_empty());
        assert!(d.record(t0 + Duration::from_secs(30), "tts error HTTP 429".into()).is_empty());
        // 超过 1 分钟再次出现：先吐出上一窗口的重复次数，再记本次
        let out = d.record(t0 + Duration::from_secs(61), "tts error HTTP 429".into());
        assert_eq!(out.len(), 2);
        assert!(out[0].contains("重复 2 次"));
        assert_eq!(out[1], "tts error HTTP 429");
    }
}
