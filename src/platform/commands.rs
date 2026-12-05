//! 平台层命令与菜单后置执行：`WinCmd` 执行、菜单动作派发、更新检查弹窗与角色包导入对话框。
use super::*;

/// 执行 Handler 返回的窗口命令
pub(super) fn apply(out: Vec<WinCmd>) {
    for cmd in out {
        match cmd {
            WinCmd::Quit => {
                do_quit();
                return;
            }
            WinCmd::Walk { dir, distance, speed } => {
                with(|s| s.start_walk(dir, distance, speed));
            }
            WinCmd::WalkStop => {
                with(|s| s.walk = None);
            }
            WinCmd::CursorPoll(ms) => {
                with(|s| {
                    s.cursor_poll = ms;
                    s.cursor_next = now_ms();
                });
            }
            WinCmd::Climb(kind) => {
                if let Some(ev) = with(|s| s.climb(kind)).flatten() {
                    emit(ev);
                }
            }
            WinCmd::Unperch => {
                with(|s| {
                    s.perch = None;
                    s.hop = None;
                    s.walk = None;
                    s.start_fall();
                });
            }
            WinCmd::Toy(t) => {
                // 先把旧 Toy 移出 STATE 再销毁窗口，避免 DestroyWindow 同步派发 WM_CAPTURECHANGED 时重入 STATE.borrow_mut()
                let old_toy = if matches!(t, ToyCmd::Spawn { .. } | ToyCmd::Remove) {
                    with(|s| s.toy.take()).flatten()
                } else {
                    None
                };
                drop(old_toy);
                if let Some(ev) = with(|s| s.toy_cmd(t)).flatten() {
                    emit(ev);
                }
            }
            WinCmd::DragMove { sx, sy } => {
                with(|s| {
                    s.dbl_pending = false;
                    s.fall = None;
                    s.walk = None;
                    s.hop = None;
                    s.perch = None;
                    s.move_to(sx - s.drag_off.0, sy - s.drag_off.1);
                });
            }
            WinCmd::DragEnd => {
                with(|s| s.start_fall());
            }
            WinCmd::Show => {
                with(|s| s.set_visible(true));
                menu::refresh();
            }
            WinCmd::Hide => {
                with(|s| s.set_visible(false));
                menu::refresh();
            }
            WinCmd::ChatInput(c) => {
                with(|s| {
                    let (x, y, h) = (s.x, s.y, s.h);
                    if let Some(chat) = s.chat.as_mut() {
                        match c {
                            ChatInputCmd::Open => {
                                chat.layout(x, y, h);
                                chat.open();
                            }
                            ChatInputCmd::Close => chat.close(),
                            ChatInputCmd::Enable(on) => chat.enable(on),
                        }
                    }
                });
                if matches!(c, ChatInputCmd::Enable(_)) {
                    menu::refresh();
                }
            }
            WinCmd::OpenSettingsPage(p) => {
                settings::open_focus_key(p);
            }
        }
    }
    rearm();
}

/// 菜单 / 托盘点击
pub(super) fn on_menu(a: MenuAction) {
    match &a {
        // 先读一遍文件，Handler 拿到的就是新配置
        MenuAction::ReloadSettings => {
            crate::core::config::reload();
            if let Some(h) = main_hwnd() {
                roast::sync_hotkey(h);
            }
        }
        // 原版：win.show(); win.focus(); 再通知渲染进程开聊天
        MenuAction::Chat => {
            FS_HIDDEN.with(|c| c.set(false));
            with(|s| s.set_visible(true));
        }
        _ => {}
    }
    PENDING.with(|q| {
        let mut q = q.borrow_mut();
        q.push_back(Pending::Ev(AppEvent::Menu(a.clone())));
        q.push_back(Pending::After(a));
    });
}

/// 平台类菜单动作（docs/ARCHITECTURE.md「菜单动作谁来执行」）
pub(super) fn after(a: MenuAction) {
    let now = now_ms();
    match a {
        MenuAction::ToggleVisible => {
            // 主人自己动了显示/隐藏：以后全屏退出时不再替她做主
            FS_HIDDEN.with(|c| c.set(false));
            let visible = with(|s| s.is_visible()).unwrap_or(true);
            with(|s| s.set_visible(!visible));
            if !visible {
                emit(AppEvent::Peek);
            }
        }
        MenuAction::CallToCenter => {
            FS_HIDDEN.with(|c| c.set(false));
            with(|s| s.call_to_center());
            emit(AppEvent::Peek);
        }
        MenuAction::PomodoroStart(m) => {
            with(|s| {
                let p = Pomodoro::start(m, pomo_now_ms());
                POMO_END.store(p.end, Ordering::Relaxed);
                s.pomodoro = Some(p);
            });
            emit(AppEvent::Pomodoro(PomodoroEv::Start { minutes: m }));
        }
        MenuAction::PomodoroStop => {
            let had = with(|s| s.pomodoro.take().is_some()).unwrap_or(false);
            POMO_END.store(0, Ordering::Relaxed);
            if had {
                emit(AppEvent::Pomodoro(PomodoroEv::Cancel));
            }
        }
        MenuAction::AutoStart(on) => sys::set_autostart(on),
        MenuAction::OpenSettings => settings::open(0),
        MenuAction::CheckUpdate => trigger_update_check(true),
        MenuAction::OpenConfigFile => {
            let f = crate::core::paths::config_file();
            if !f.exists() {
                crate::core::config::reload(); // 确保文件存在且字段齐全
            }
            open_path(&f);
        }
        MenuAction::OpenDataDir => {
            let d = crate::core::paths::data_dir();
            let _ = std::fs::create_dir_all(&d);
            open_path(&d);
        }
        MenuAction::OpenSongDir => {
            let d = crate::core::paths::songs_dir();
            let _ = std::fs::create_dir_all(&d);
            open_path(&d);
        }
        MenuAction::ReloadSettings => {
            let cfg = crate::core::config::get();
            let dpi = f32::from_bits(DPI_BITS.load(Ordering::Relaxed));
            with(|s| {
                s.reminders.reschedule(&cfg.reminders, now);
                s.set_watch(cfg.moyu.enabled, now);
                s.set_scale(dpi * cfg.scale);
            });
            crate::services::audio::apply_config_volume();
            volume::sync_if_open();
            quick_panel::sync_if_open();
            apply_fs_autohide(sense::is_fullscreen());
        }
        MenuAction::VolumePopup => {
            FS_HIDDEN.with(|c| c.set(false));
            with(|s| s.set_visible(true));
            quick_panel::hide();
            volume::open_interactive();
        }
        MenuAction::ForgetChat => {
            chat::clear_input_history();
        }
        MenuAction::Moyu(on) => {
            with(|s| s.set_watch(on, now));
        }
        MenuAction::Quit => do_quit(),
        MenuAction::Memo(crate::types::MemoAct::OpenFile) => open_path(&crate::core::memo::ensure_file()),
        MenuAction::Memo(crate::types::MemoAct::OpenWindow) => settings::open(3),
        MenuAction::Report => settings::open(4),
        MenuAction::Roast => roast::trigger(),
        MenuAction::ExportChat => {
            let res = match report::export_chat() {
                Ok(p) => {
                    report::reveal(&p);
                    Ok(())
                }
                Err(report::ExportErr::Empty) => Err(true),
                Err(report::ExportErr::Io(e)) => {
                    crate::core::log::log(&format!("chat export: {e}"));
                    Err(false)
                }
            };
            post_event(AppEvent::ChatExported(res));
        }
        MenuAction::Mind(crate::types::MindAct::OpenFile) => open_path(&crate::core::memory::ensure_file()),
        // 清空记忆：推迟到 pump() 外弹模态确认框，避免在 PUMPING=true 期间阻塞事件队列
        MenuAction::Mind(crate::types::MindAct::ClearAsk) => {
            if let Some(h) = main_hwnd() {
                win::post_message(h, WM_APP_CLEAR_MIND, 0, 0);
            }
        }
        // 「🎭 角色」→「打开皮肤文件夹」（不存在先建）
        MenuAction::Costume(c) if c == crate::core::skin::MENU_OPEN => open_path(&crate::core::skin::ensure_dir()),
        // 「🎭 角色」→「导入角色包 (.zip)…」：推迟到 pump() 外弹系统文件选择框
        MenuAction::Costume(c) if c == crate::core::skin::MENU_IMPORT => {
            if let Some(h) = main_hwnd() {
                win::post_message(h, WM_APP_IMPORT_SKIN, 0, 0);
            }
        }
        _ => {}
    }
    menu::refresh();
    quick_panel::sync_if_open();
}

/// 启动后后台静默检查一次更新（失败不打扰；发现新版本自动刷新托盘/菜单与设置页提示）
pub(super) fn spawn_startup_update_check() {
    let _ = std::thread::Builder::new().name("hakimi-update-boot".into()).spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(12));
        if main_hwnd().is_none() {
            return;
        }
        trigger_update_check(false);
    });
}

/// 发起检查更新；manual = true 时弹出中文结果对话框，false 时仅静默更新菜单/托盘提示
pub(crate) fn trigger_update_check(manual: bool) {
    if manual && let Some(info) = crate::services::update::cached_newer() {
        UPDATE_QUEUE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back((true, Ok(crate::services::update::UpdateCheck { info, newer: true })));
        if let Some(h) = main_hwnd() {
            win::post_message(h, WM_APP_UPDATE, 0, 0);
        }
        return;
    }
    if UPDATE_CHECKING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("hakimi-update-check".into()).spawn(move || {
        let res = crate::services::update::check_info();
        UPDATE_CHECKING.store(false, Ordering::Release);
        UPDATE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_back((manual, res));
        if let Some(h) = main_hwnd() {
            win::post_message(h, WM_APP_UPDATE, 0, 0);
        }
    });
    if spawned.is_err() {
        UPDATE_CHECKING.store(false, Ordering::Release);
    }
}

pub(super) fn on_update_results() {
    let items: Vec<_> = UPDATE_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
    for (manual, res) in items {
        menu::refresh();
        let owner = main_hwnd();
        let cur = crate::services::update::CURRENT;
        match res {
            Ok(chk) if chk.newer => {
                crate::core::log::log(&format!("update available: {} (current v{})", chk.info.tag, cur));
                if manual {
                    let mut body = format!("发现新版本 {}（当前 v{}）！", chk.info.tag, cur);
                    if !chk.info.notes.is_empty() {
                        body.push_str(&format!("\n\n更新内容：\n{}", chk.info.notes));
                    }
                    if let Some(sha) = &chk.info.sha256 {
                        body.push_str(&format!("\n\nSHA256 校验：\n{sha}"));
                    }
                    body.push_str("\n\n是否现在打开 GitHub Releases 下载最新版？");
                    let title = sys::wide("哈基米桌宠 · 发现新版本");
                    let msg = sys::wide(&body);
                    // SAFETY: msg 与 title 均为 NUL 结尾的 UTF-16 缓冲区，在 MessageBoxW 阻塞返回前持续存活。
                    let r = unsafe {
                        MessageBoxW(
                            owner,
                            windows::core::PCWSTR(msg.as_ptr()),
                            windows::core::PCWSTR(title.as_ptr()),
                            MB_YESNO | MB_ICONINFORMATION,
                        )
                    };
                    if r == IDYES {
                        sys::open_url(&chk.info.url);
                    }
                }
            }
            Ok(chk) => {
                if manual {
                    let body = format!("当前 v{cur} 已经是最新版本啦（GitHub 最新：{}）。", chk.info.tag);
                    let title = sys::wide("哈基米桌宠 · 检查更新");
                    let msg = sys::wide(&body);
                    // SAFETY: msg 与 title 均为 NUL 结尾的 UTF-16 缓冲区，在 MessageBoxW 阻塞返回前持续存活。
                    unsafe {
                        let _ = MessageBoxW(
                            owner,
                            windows::core::PCWSTR(msg.as_ptr()),
                            windows::core::PCWSTR(title.as_ptr()),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
            }
            Err(e) => {
                if manual {
                    let body = format!("检查更新失败：{e}\n\n是否直接打开 GitHub Releases 页面手动查看？");
                    let title = sys::wide("哈基米桌宠 · 检查更新");
                    let msg = sys::wide(&body);
                    // SAFETY: msg 与 title 均为 NUL 结尾的 UTF-16 缓冲区，在 MessageBoxW 阻塞返回前持续存活。
                    let r = unsafe {
                        MessageBoxW(
                            owner,
                            windows::core::PCWSTR(msg.as_ptr()),
                            windows::core::PCWSTR(title.as_ptr()),
                            MB_YESNO | MB_ICONWARNING,
                        )
                    };
                    if r == IDYES {
                        sys::open_url(crate::services::update::RELEASES_URL);
                    }
                }
            }
        }
    }
}

/// 弹出 .zip 选择框（支持测试环境变量 `HAKIMI_IMPORT_ZIP_PATH` 免弹窗注入）
pub(super) fn pick_skin_zip(owner: Option<HWND>) -> Option<std::path::PathBuf> {
    if let Ok(test_path) = std::env::var("HAKIMI_IMPORT_ZIP_PATH") {
        let t = test_path.trim();
        if !t.is_empty() {
            return Some(std::path::PathBuf::from(t));
        }
    }
    // SAFETY: UI 线程已通过 CoInitializeEx 初始化 STA COM；过滤器数组在调用期间存活，GetDisplayName 返回的 PWSTR 立即经 CoTaskMemFree 释放。
    unsafe {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
        use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
        use windows::Win32::UI::Shell::{
            FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
        };
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = dlg.SetTitle(w!("选择角色包压缩文件 (.zip)"));
        let filters = [COMDLG_FILTERSPEC { pszName: w!("角色包 (.zip)"), pszSpec: w!("*.zip") }];
        let _ = dlg.SetFileTypes(&filters);
        if let Ok(opts) = dlg.GetOptions() {
            let _ = dlg.SetOptions(opts | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_FORCEFILESYSTEM);
        }
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        path_str.map(std::path::PathBuf::from)
    }
}

/// 安全校验解压 `.zip` 角色包并立即切换激活，气泡弹出检查报告（失败则弹汗滴提示气泡）
pub(super) fn import_skin_zip_and_activate(path: &std::path::Path) {
    match crate::core::skin_import::import_zip(path, &crate::core::skin::ensure_dir()) {
        Ok(report) => {
            let id = report.id.clone();
            crate::core::skin_import::store_last_report(report);
            let _ = crate::core::skin::rescan();
            on_menu(MenuAction::Costume(format!("{}{id}", crate::core::skin::MENU_PREFIX)));
            pump();
            menu::refresh();
        }
        Err(err) => {
            crate::core::log::log(&format!("skin import failed ({}): {err}", path.display()));
            emit(AppEvent::RoastNote(format!("导入角色包失败喵：{err}")));
            pump();
        }
    }
}
