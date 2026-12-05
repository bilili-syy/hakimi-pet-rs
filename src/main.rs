// 哈基米桌宠 · Rust 版 —— 入口
// 模块结构见 docs/ARCHITECTURE.md；跨模块类型在 types.rs
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![deny(clippy::undocumented_unsafe_blocks)]

mod app;
mod assets;
mod behavior;
mod core;
mod platform;
mod render;
mod services;
mod types;

fn main() {
    // `--event ...`：把事件交给正在跑的那只后退出，不起宠物（platform/ipc.rs）；加 `--quiet` 时宠物没开也静默退 0（供编码助手 Hook 用）
    let args: Vec<String> = std::env::args().collect();
    if let Some(res) = platform::ipc::parse_args_ext(&args) {
        let code = match res {
            Ok((ev, quiet)) => if platform::ipc::send(&ev) || quiet { 0 } else { 1 },
            Err(_) => 1,
        };
        std::process::exit(code);
    }
    core::log::log(&format!("start {}", env!("CARGO_PKG_VERSION")));
    // release 是 windows 子系统，panic 没有控制台可写，以前闪退什么都不留；记进日志方便排查
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        core::log::log(&format!("PANIC {info}\n{bt}"));
    }));
    core::config::reload();
    platform::run(|tx| Box::new(app::App::new(tx)));
}
