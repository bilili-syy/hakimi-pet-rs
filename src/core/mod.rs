//! 核心数据层（负责人：B 路「服务与数据」）
//! 公开函数签名是约定，别改名改参数；内部实现随意。
pub mod config;
pub mod costume;
pub mod legacy_cleanup;
pub mod log;
pub mod memo;
pub mod memory;
pub mod paths;
pub mod save;
pub mod secret;
pub mod session;
pub mod skin;
pub mod skin_import;
pub mod stats;
pub mod usage;
