//! TTS 本地缓存（硬链接双键去重、按物理文件 ID 准确淘汰）、内置台词查找与旧版 `.wav` 一次性迁移。
use super::*;

/// 原版 cacheKey：sha1([mode, voice, mode==clone ? '' : style, mood, text].join('|'))；
/// sovits 模式把参考音频路径与参考文本编进键里；角色包自定义了 clone_ref 时也编进键里避免与哈基米原声撞缓存
pub fn cache_key(t: &TtsConfig, text: &str, mood: Option<VoiceMood>) -> String {
    if t.mode == "sovits" {
        return sha1_hex(&["sovits", t.sovits_ref.trim(), t.sovits_prompt.trim(), mood_key(mood), text].join("|"));
    }
    if t.mode == "clone" && !t.clone_ref.trim().is_empty() {
        return sha1_hex(&["clone-skin", t.clone_ref.trim(), mood_key(mood), text].join("|"));
    }
    let style = if t.mode == "clone" { "" } else { t.style.as_str() };
    sha1_hex(&[t.mode.as_str(), t.voice.as_str(), style, mood_key(mood), text].join("|"))
}

/// 原版 textKey：'T' + sha1([mode, voice, text].join('|'))
pub fn text_key(t: &TtsConfig, text: &str) -> String {
    if t.mode == "sovits" {
        return format!("T{}", sha1_hex(&["sovits", t.sovits_ref.trim(), t.sovits_prompt.trim(), text].join("|")));
    }
    if t.mode == "clone" && !t.clone_ref.trim().is_empty() {
        return format!("T{}", sha1_hex(&["clone-skin", t.clone_ref.trim(), text].join("|")));
    }
    if t.mode == "design" {
        return format!("T{}", sha1_hex(&["design", t.voice.as_str(), t.style.as_str(), text].join("|")));
    }
    format!("T{}", sha1_hex(&[t.mode.as_str(), t.voice.as_str(), text].join("|")))
}

/// 内置台词能不能播（它们是 Ogg Vorbis，rodio 能解；Opus 不行）。
/// 保险：启动后第一次用到时拿一个文件试解一次，万一换进了解不了的格式就跳过内置台词，走 tts-cache / 在线合成。
pub fn bundled_playable() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        let ok = crate::assets::get("voice/lines.json")
            .and_then(|b| serde_json::from_slice::<Value>(b).ok())
            .and_then(|v| {
                let t = TtsConfig::default();
                v.as_object()?.keys().find_map(|k| bundled(&t, k))
            })
            .is_some_and(crate::services::audio::can_decode);
        if !ok && !cfg!(test) {
            crate::core::log::log("bundled voice lines not decodable, using tts-cache / MiMo");
        }
        ok
    })
}

/// 内置台词（仅在哈基米默认声线下启用：未指定自定义 clone_ref 的 clone 模式，或未指定 sovitsRef 的默认 GPT-SoVITS 模式）
pub fn bundled(t: &TtsConfig, text: &str) -> Option<&'static [u8]> {
    let default_hakimi = (t.mode == "clone" && t.clone_ref.trim().is_empty())
        || (t.mode == "sovits" && t.sovits_ref.trim().is_empty());
    if !default_hakimi {
        return None;
    }
    crate::assets::get(&format!("voice/lines/{}.ogg", &sha1_hex(text)[..16]))
}

fn cache_dir() -> PathBuf {
    crate::core::paths::tts_cache_dir()
}

/// 内置 → 缓存（命中缓存会更新修改时间，LRU）
pub fn read_cache(t: &TtsConfig, text: &str, mood: Option<VoiceMood>) -> Option<Vec<u8>> {
    // 角色包的 voiceDir（文件名规则同内置台词）优先；放不出来的格式跳过
    if let Some(b) = crate::core::skin::voice_line(text).filter(|b| crate::services::audio::can_decode(b)) {
        crate::core::log::trace(&format!("voice skin {text}"));
        return Some(b);
    }
    if let Some(b) = bundled(t, text).filter(|_| bundled_playable()) {
        crate::core::log::trace(&format!("voice bundled {text}"));
        return Some(b.to_vec());
    }
    for k in [cache_key(t, text, mood), text_key(t, text)] {
        let Some(file) = CACHE_EXTS.iter().map(|e| cache_dir().join(format!("{k}.{e}"))).find(|f| f.is_file()) else {
            continue;
        };
        if let Ok(buf) = std::fs::read(&file) {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&file) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
            crate::core::log::trace(&format!("voice cache {text}"));
            return Some(buf);
        }
    }
    None
}

/// 音频内容 → 缓存扩展名
pub(super) fn audio_ext(b: &[u8]) -> &'static str {
    if b.starts_with(b"RIFF") {
        "wav"
    } else if b.starts_with(b"ID3") || (b.len() > 1 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0) {
        "mp3"
    } else {
        "wav"
    }
}

pub(super) fn write_cache(t: &TtsConfig, text: &str, mood: Option<VoiceMood>, audio: &[u8]) {
    write_cache_in(&cache_dir(), &cache_key(t, text, mood), &text_key(t, text), audio);
    trim_cache_in(&cache_dir(), MAX_CACHE, MAX_CACHE_BYTES);
}

/// 存一份；第二个键用硬链接指过去（不占第二份空间），硬链接失败再复制
fn write_cache_in(dir: &std::path::Path, key: &str, text_key: &str, audio: &[u8]) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let ext = audio_ext(audio);
    // 同一个键的旧格式文件先删，免得读到旧的
    for k in [key, text_key] {
        for e in CACHE_EXTS {
            let _ = std::fs::remove_file(dir.join(format!("{k}.{e}")));
        }
    }
    let main = dir.join(format!("{key}.{ext}"));
    if std::fs::write(&main, audio).is_err() {
        return;
    }
    if key == text_key {
        return;
    }
    let alias = dir.join(format!("{text_key}.{ext}"));
    if std::fs::hard_link(&main, &alias).is_err() {
        let _ = std::fs::write(&alias, audio);
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum GroupKey {
    /// Windows 文件唯一标识 (卷序列号, FileIndexHigh, FileIndexLow)：硬链接共享同一 ID，复制回退或不同台词各自独立
    FileId(u32, u32, u32),
    Path(PathBuf),
}

/// 获取文件的底层唯一物理标识，准确区分「真硬链接」与「复制回退 / 同秒同大小的不同文件」
fn file_identity(path: &std::path::Path) -> Option<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

    let file = std::fs::File::open(path).ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file 在本次调用期间保持有效打开状态，info 为栈上可变结构体
    let ok = unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info).is_ok() };
    ok.then_some((info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow))
}

fn is_dotfile(path: &std::path::Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'))
}

/// 按修改时间淘汰，直到句数和总大小都在上限内。
/// 同一句的两个硬链接通过底层文件 ID 归为一组，物理字节只算一次；复制回退或同秒同大小的不同文件各自成组、准确计费。
fn trim_cache_in(dir: &std::path::Path, max_entries: usize, max_bytes: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    struct Group {
        mtime: std::time::SystemTime,
        size: u64,
        paths: Vec<PathBuf>,
    }
    let mut groups: std::collections::HashMap<GroupKey, Group> = std::collections::HashMap::new();
    for e in rd.flatten() {
        let path = e.path();
        if is_dotfile(&path) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() {
            continue;
        }
        let Ok(t) = m.modified() else { continue };
        let key = file_identity(&path)
            .map(|(v, hi, lo)| GroupKey::FileId(v, hi, lo))
            .unwrap_or_else(|| GroupKey::Path(path.clone()));
        let g = groups.entry(key).or_insert_with(|| Group { mtime: t, size: m.len(), paths: Vec::new() });
        if t > g.mtime {
            g.mtime = t;
        }
        g.paths.push(path);
    }
    let mut list: Vec<Group> = groups.into_values().collect();
    for g in &mut list {
        g.paths.sort();
    }
    list.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.paths.first().cmp(&b.paths.first())));
    let (mut n, mut bytes, mut full) = (0usize, 0u64, false);
    for g in list {
        if !full && n < max_entries && bytes.saturating_add(g.size) <= max_bytes {
            n += 1;
            bytes = bytes.saturating_add(g.size);
        } else {
            full = true;
            for p in g.paths {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

/// 一次性清理旧版遗留的 .wav 缓存（按需会重新合成 mp3），写标记后不再清理新产生的流式 .wav
fn migrate_legacy_wavs_in(dir: &std::path::Path) -> (usize, u64) {
    if !dir.is_dir() {
        return (0, 0);
    }
    let marker = dir.join(WAV_MIGRATION_MARKER);
    if marker.exists() {
        return (0, 0);
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return (0, 0) };
    let mut seen_ids: std::collections::HashSet<(u32, u32, u32)> = std::collections::HashSet::new();
    let mut removed = 0usize;
    let mut freed = 0u64;
    for e in rd.flatten() {
        let path = e.path();
        if !path.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("wav")) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() {
            continue;
        }
        let unique = file_identity(&path).map(|id| seen_ids.insert(id)).unwrap_or(true);
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
            if unique {
                freed = freed.saturating_add(m.len());
            }
        }
    }
    let _ = std::fs::write(&marker, format!("cleaned={removed} freed_bytes={freed}\n"));
    if removed > 0 {
        crate::core::log::log(&format!(
            "tts cache: cleaned {removed} legacy .wav files ({:.2} MB)",
            freed as f64 / (1024.0 * 1024.0)
        ));
    }
    (removed, freed)
}

fn maintain_cache_in(dir: &std::path::Path, max_entries: usize, max_bytes: u64) {
    let _ = migrate_legacy_wavs_in(dir);
    trim_cache_in(dir, max_entries, max_bytes);
}

/// 启动后在后台线程清理一次旧版 .wav 残留并按上限裁剪 tts-cache（不阻塞 UI）
pub fn start_maintenance() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("hakimi-tts-trim".into()).spawn(|| {
            maintain_cache_in(&cache_dir(), MAX_CACHE, MAX_CACHE_BYTES);
        });
    });
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hk-tts-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn one_copy_two_keys() {
        let d = tmp("dedupe");
        let wav = tests_support::tiny_wav();
        write_cache_in(&d, "k1", "Tk1", &wav);
        assert_eq!(std::fs::read(d.join("k1.wav")).unwrap(), wav);
        assert_eq!(std::fs::read(d.join("Tk1.wav")).unwrap(), wav);
        // mp3 内容存成 .mp3，并替掉同键的旧 wav
        let mp3 = crate::assets::get("voice/hakimi-voice.mp3").unwrap();
        assert_eq!(audio_ext(mp3), "mp3");
        write_cache_in(&d, "k1", "Tk1", mp3);
        assert!(!d.join("k1.wav").exists() && !d.join("Tk1.wav").exists());
        assert_eq!(std::fs::read(d.join("Tk1.mp3")).unwrap(), mp3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trim_by_count_and_bytes() {
        let d = tmp("trim");
        for i in 0..6 {
            write_cache_in(&d, &format!("k{i}"), &format!("T{i}"), &vec![i as u8; 1000 + i]);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // 12 个文件、6 份内容；按大小只留得下最新的 3 句（硬链接不重复计）
        trim_cache_in(&d, 100, 3100);
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        assert_eq!(left.len(), 6, "{left:?}");
        assert!(left.iter().any(|f| f == "T3.wav") && !left.iter().any(|f| f.starts_with("k2") || f.starts_with("T2")));
        assert!(left.iter().any(|f| f.starts_with("k5")));
        trim_cache_in(&d, 1, u64::MAX);
        // 按句数：留最新一句的两个键
        assert!(d.join("k5.wav").exists() && d.join("T5.wav").exists());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trim_copy_fallback_counts_both_physical_files() {
        let d = tmp("copy-fallback");
        std::fs::create_dir_all(&d).unwrap();
        // 模拟硬链接失败走复制回退：两个独立文件，内容/大小/修改时间都相同，共占 2000 字节
        let payload = vec![0xAAu8; 1000];
        let a = d.join("k1.mp3");
        let b = d.join("Tk1.mp3");
        std::fs::write(&a, &payload).unwrap();
        std::fs::write(&b, &payload).unwrap();
        let ts = std::time::SystemTime::now();
        let _ = std::fs::OpenOptions::new().write(true).open(&a).and_then(|f| f.set_modified(ts));
        let _ = std::fs::OpenOptions::new().write(true).open(&b).and_then(|f| f.set_modified(ts));
        // 上限 1500 字节：复制回退占 2000 字节，必须裁掉其中一份，总计 ≤ 1500
        trim_cache_in(&d, 100, 1500);
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "copy-fallback files must be counted separately");
        let total: u64 = left.iter().map(|e| e.metadata().unwrap().len()).sum();
        assert!(total <= 1500);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trim_same_second_same_size_distinct_clips_not_misgrouped() {
        let d = tmp("same-sec-same-size");
        std::fs::create_dir_all(&d).unwrap();
        // 两句不同台词，各自硬链接一对，刻意设成完全相同的修改时间和字节长度
        let clip_a = vec![0x11u8; 1024];
        let clip_b = vec![0x22u8; 1024];
        write_cache_in(&d, "a1", "Ta1", &clip_a);
        write_cache_in(&d, "b1", "Tb1", &clip_b);
        let ts = std::time::SystemTime::now();
        for name in ["a1.wav", "Ta1.wav", "b1.wav", "Tb1.wav"] {
            let _ = std::fs::OpenOptions::new().write(true).open(d.join(name)).and_then(|f| f.set_modified(ts));
        }
        // 只留 1 句（或 1500 字节）：只能保留其中一组（2 个硬链接），绝不能归错成 1 组而全留或全删
        trim_cache_in(&d, 1, 1500);
        let mut left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left.len(), 2, "must keep exactly one hard-linked pair: {left:?}");
        let kept_a = left.iter().all(|f| f.contains("a1"));
        let kept_b = left.iter().all(|f| f.contains("b1"));
        assert!(kept_a ^ kept_b, "kept files must belong to one single clip: {left:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn migrate_legacy_wavs_once_and_trim_under_limit() {
        let d = tmp("migrate-wav");
        std::fs::create_dir_all(&d).unwrap();
        // 写入旧版 .wav（硬链接对）和 .mp3
        let wav = tests_support::tiny_wav();
        write_cache_in(&d, "old1", "Told1", &wav);
        write_cache_in(&d, "old2", "Told2", &wav);
        let mp3 = crate::assets::get("voice/hakimi-voice.mp3").unwrap();
        write_cache_in(&d, "keep1", "Tkeep1", mp3);
        std::thread::sleep(std::time::Duration::from_millis(20));
        write_cache_in(&d, "keep2", "Tkeep2", mp3);

        // 限制只放得下 1 份 mp3
        let limit = mp3.len() as u64 + 128;
        maintain_cache_in(&d, 100, limit);
        assert!(d.join(WAV_MIGRATION_MARKER).is_file());
        assert!(!d.join("old1.wav").exists() && !d.join("Told1.wav").exists());
        assert!(!d.join("old2.wav").exists() && !d.join("Told2.wav").exists());
        assert!(!d.join("keep1.mp3").exists() && d.join("keep2.mp3").exists() && d.join("Tkeep2.mp3").exists());

        // 迁移后新写的流式 .wav 不会被再次删掉
        write_cache_in(&d, "newstream", "Tnewstream", &wav);
        maintain_cache_in(&d, 100, mp3.len() as u64 + wav.len() as u64 + 1024);
        assert!(d.join("newstream.wav").exists() && d.join("Tnewstream.wav").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
