//! 数据目录：默认 `%APPDATA%\hakimi-pet\`（和 Electron 版共用），支持环境变量 `HAKIMI_DATA_DIR` 覆盖。
//! 单元测试（`#[cfg(test)]`）下默认自动隔离到进程级临时目录 `<temp>/hakimi-test-<pid>`，避免污染真实用户数据与日志。
//! 切换到自定义角色包 `<id>` 时，聊天记录与长期记忆自动隔离到 `skins-data\<id>\`，内置哈基米保持原路径不变。
use std::ffi::OsStr;
use std::path::PathBuf;

/// 允许通过环境变量显式指定数据目录（用于脚本、基准测试或手动隔离运行）
pub const DATA_DIR_ENV: &str = "HAKIMI_DATA_DIR";

fn non_empty_path(v: Option<&OsStr>) -> Option<PathBuf> {
    let raw = v?;
    let empty = raw.to_str().map_or(raw.is_empty(), |s| s.trim().is_empty());
    (!empty).then(|| PathBuf::from(raw))
}

fn resolve_data_dir(override_dir: Option<&OsStr>, appdata: Option<&OsStr>, test_default: Option<PathBuf>) -> PathBuf {
    if let Some(p) = non_empty_path(override_dir) {
        return p;
    }
    if let Some(p) = test_default {
        return p;
    }
    let base = non_empty_path(appdata).unwrap_or_else(|| PathBuf::from("."));
    base.join("hakimi-pet")
}

pub fn data_dir() -> PathBuf {
    let override_dir = std::env::var_os(DATA_DIR_ENV);
    #[cfg(test)]
    let test_default = Some(std::env::temp_dir().join(format!("hakimi-test-{}", std::process::id())));
    #[cfg(not(test))]
    let test_default: Option<PathBuf> = None;
    let appdata = std::env::var_os("APPDATA");
    resolve_data_dir(override_dir.as_deref(), appdata.as_deref(), test_default)
}

/// 纯函数：给定数据根目录和当前角色 ID，计算该角色的数据目录（便于单元测试在临时目录下验证隔离逻辑）
pub fn skin_data_dir_in(base: &std::path::Path, id: &str) -> PathBuf {
    if id.is_empty() || id == super::skin::BUILTIN_ID {
        return base.to_path_buf();
    }
    super::skin::safe_single_id(id)
        .map(|safe| base.join("skins-data").join(safe))
        .unwrap_or_else(|| base.to_path_buf())
}

/// 当前角色的专属数据目录：内置哈基米走根目录 `data_dir()`（100% 兼容旧存档）；
/// 自定义角色走 `data_dir()/skins-data/<id>`，互不串记忆、互不串聊天记录，且打包分享 `skins/<id>` 时不会误把私人记忆带出去。
pub fn active_skin_data_dir() -> PathBuf {
    skin_data_dir_in(&data_dir(), &super::skin::active_id())
}

pub fn config_file() -> PathBuf { data_dir().join("config.json") }
pub fn save_file() -> PathBuf { data_dir().join("save.json") }
pub fn chat_file() -> PathBuf { active_skin_data_dir().join("chat.json") }
pub fn tts_cache_dir() -> PathBuf { data_dir().join("tts-cache") }
pub fn songs_dir() -> PathBuf { data_dir().join("songs") }
pub fn log_file() -> PathBuf { data_dir().join("hakimi.log") }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_prefers_override_then_test_default_then_appdata() {
        let ov = OsStr::new(r"D:\custom\hakimi");
        let app = OsStr::new(r"C:\Users\me\AppData\Roaming");
        let td = Some(PathBuf::from(r"C:\Temp\hakimi-test-42"));

        // 显式 HAKIMI_DATA_DIR 优先于测试默认和 APPDATA
        assert_eq!(resolve_data_dir(Some(ov), Some(app), td.clone()), PathBuf::from(r"D:\custom\hakimi"));
        // 空白覆盖值自动忽略
        assert_eq!(resolve_data_dir(Some(OsStr::new("   ")), Some(app), td.clone()), PathBuf::from(r"C:\Temp\hakimi-test-42"));
        // 无覆盖时，测试模式走临时目录，非测试模式走 APPDATA\hakimi-pet
        assert_eq!(resolve_data_dir(None, Some(app), td), PathBuf::from(r"C:\Temp\hakimi-test-42"));
        assert_eq!(resolve_data_dir(None, Some(app), None), PathBuf::from(r"C:\Users\me\AppData\Roaming\hakimi-pet"));
        assert_eq!(resolve_data_dir(None, None, None), PathBuf::from(r".\hakimi-pet"));
    }

    #[test]
    fn cfg_test_data_dir_and_log_are_isolated_from_real_appdata() {
        let d = data_dir();
        if std::env::var_os(DATA_DIR_ENV).is_none() {
            assert!(d.starts_with(std::env::temp_dir()), "test data_dir must live under temp_dir: {d:?}");
            if let Some(app) = std::env::var_os("APPDATA") {
                assert_ne!(d, PathBuf::from(app).join("hakimi-pet"));
            }
        }
        // 日志落到隔离后的 log_file()
        crate::core::log::log("test-isolation-probe");
        let lf = log_file();
        assert!(lf.starts_with(&d));
        assert!(lf.is_file());
    }
}
