//! 清理旧版 Electron 遗留在 `%APPDATA%\hakimi-pet` 中的浏览器缓存与状态文件。
//!
//! 严格按白名单精确匹配顶层条目，绝不触碰任何 Rust 版用户数据
//! （`config.json`、`save.json`、`chat*.json`、`memo.json`、`memory.json`、`usage.json`、`songs`、`tts-cache`、`skins*` 等）。
use std::path::Path;

/// 允许清理的旧版 Electron 残留白名单（仅限数据目录顶层精确名称）
pub const WHITELIST: [&str; 13] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "Dictionaries",
    "Local Storage",
    "Network",
    "Shared Dictionary",
    "blob_storage",
    "SharedStorage",
    "Local State",
    "Preferences",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub items: Vec<String>,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanReport {
    pub removed: usize,
    pub freed_bytes: u64,
    pub failed: Vec<String>,
}

fn entry_bytes(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut sum = 0u64;
    let Ok(rd) = std::fs::read_dir(path) else { return 0 };
    for e in rd.flatten() {
        sum = sum.saturating_add(entry_bytes(&e.path()));
    }
    sum
}

/// 扫描指定数据目录下的旧版 Electron 白名单残留（不删除）
pub fn scan_in(dir: &Path) -> ScanReport {
    let mut report = ScanReport::default();
    if !dir.is_dir() {
        return report;
    }
    for name in WHITELIST {
        let path = dir.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() || meta.is_dir() {
            report.items.push(name.to_string());
            report.total_bytes = report.total_bytes.saturating_add(entry_bytes(&path));
        }
    }
    report
}

/// 扫描当前用户数据目录
pub fn scan() -> ScanReport {
    scan_in(&super::paths::data_dir())
}

/// 仅删除指定数据目录下命中 [`WHITELIST`] 的旧版 Electron 残留
pub fn clean_in(dir: &Path) -> CleanReport {
    let mut report = CleanReport::default();
    if !dir.is_dir() {
        return report;
    }
    for name in WHITELIST {
        let path = dir.join(name);
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let bytes = entry_bytes(&path);
        let res = if meta.is_dir() {
            std::fs::remove_dir_all(&path)
        } else if meta.is_file() {
            std::fs::remove_file(&path)
        } else {
            continue;
        };
        match res {
            Ok(()) => {
                report.removed += 1;
                report.freed_bytes = report.freed_bytes.saturating_add(bytes);
            }
            Err(_) => report.failed.push(name.to_string()),
        }
    }
    if report.removed > 0 || !report.failed.is_empty() {
        super::log::log(&format!(
            "legacy electron cleanup: removed {} items ({:.2} MB), failed {}",
            report.removed,
            report.freed_bytes as f64 / (1024.0 * 1024.0),
            report.failed.len()
        ));
    }
    report
}

/// 清理当前用户数据目录下的旧版 Electron 残留
pub fn clean() -> CleanReport {
    clean_in(&super::paths::data_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_only_electron_whitelist_and_preserves_user_data() {
        let dir = std::env::temp_dir().join(format!("hakimi-legacy-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. 构造全部 13 个旧版 Electron 白名单残留
        for name in WHITELIST {
            let p = dir.join(name);
            if matches!(name, "Local State" | "Preferences" | "SharedStorage") {
                std::fs::write(&p, b"legacy-file-bytes").unwrap();
            } else {
                std::fs::create_dir_all(p.join("sub")).unwrap();
                std::fs::write(p.join("sub").join("blob.bin"), vec![1u8; 256]).unwrap();
            }
        }

        // 2. 构造全部受保护的用户数据文件与目录
        let protected_files = [
            ("config.json", r#"{"provider":"gemini"}"#),
            ("save.json", r#"{"hunger":80}"#),
            ("chat.json", "[]"),
            ("chat-log.json", "[]"),
            ("memo.json", "[]"),
            ("memory.json", "[]"),
            ("usage.json", "{}"),
            ("hakimi.log", "ok\n"),
        ];
        for (name, body) in protected_files {
            std::fs::write(dir.join(name), body).unwrap();
        }
        let protected_dirs = [
            ("songs", "demo.mp3"),
            ("tts-cache", "abc.mp3"),
            ("skins", "demo/skin.json"),
            ("skins-data", "demo/chat.json"),
        ];
        for (dname, rel) in protected_dirs {
            let full = dir.join(dname).join(rel);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(&full, b"keep-me").unwrap();
        }

        let scan = scan_in(&dir);
        assert_eq!(scan.items.len(), WHITELIST.len());
        assert_eq!(scan.total_bytes, 3 * 17 + 10 * 256);

        let cleaned = clean_in(&dir);
        assert_eq!(cleaned.removed, WHITELIST.len());
        assert_eq!(cleaned.freed_bytes, scan.total_bytes);
        assert!(cleaned.failed.is_empty());

        // 白名单全部清空
        for name in WHITELIST {
            assert!(!dir.join(name).exists(), "{name} should have been removed");
        }
        // 受保护数据 100% 原样保留
        for (name, body) in protected_files {
            assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), body);
        }
        for (dname, rel) in protected_dirs {
            assert_eq!(std::fs::read(dir.join(dname).join(rel)).unwrap(), b"keep-me");
        }

        // 再次扫描/清理幂等返回 0
        let scan2 = scan_in(&dir);
        assert!(scan2.items.is_empty() && scan2.total_bytes == 0);
        let cleaned2 = clean_in(&dir);
        assert_eq!(cleaned2.removed, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
