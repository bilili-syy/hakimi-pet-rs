//! 主窗口消息处理（`wndproc`）：鼠标交互、拖拽、滚轮、拖入角色包、热键、IPC 与电源/DPI 消息。
use super::*;

impl Plat {
    pub(super) fn mouse_pos(&self, lp: LPARAM) -> (f32, f32, i32, i32) {
        let cx = (lp.0 & 0xffff) as u16 as i16 as i32;
        let cy = ((lp.0 >> 16) & 0xffff) as u16 as i16 as i32;
        (cx as f32 / self.scale, cy as f32 / self.scale, self.x + cx, self.y + cy)
    }
}

fn mouse(lp: LPARAM, f: impl FnOnce(&mut Plat, (f32, f32, i32, i32)) -> MouseEv) {
    if let Some(ev) = with(|s| {
        let p = s.mouse_pos(lp);
        f(s, p)
    }) {
        emit(AppEvent::Mouse(ev));
        pump();
    }
}

pub(super) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_APP_EVENT => {
                let evs: Vec<AppEvent> = EVENT_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
                for e in evs {
                    emit(e);
                }
                pump();
                LRESULT(0)
            }
            WM_APP_MENU => {
                let ids: Vec<String> = MENU_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
                for id in ids {
                    if let Some(a) = menu::action_for(&id) {
                        on_menu(a);
                    }
                }
                pump();
                LRESULT(0)
            }
            WM_APP_CLEAR_MIND => {
                if mind_menu::confirm_clear(main_hwnd()) {
                    on_menu(MenuAction::Mind(crate::types::MindAct::Clear));
                    pump();
                }
                LRESULT(0)
            }
            WM_APP_IMPORT_SKIN => {
                if let Some(p) = pick_skin_zip(main_hwnd()) {
                    import_skin_zip_and_activate(&p);
                }
                LRESULT(0)
            }
            WM_APP_UPDATE => {
                on_update_results();
                LRESULT(0)
            }
            WM_DROPFILES => {
                use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
                let hdrop = HDROP(wp.0 as *mut _);
                let count = DragQueryFileW(hdrop, 0xffff_ffff, None);
                let mut picked = None;
                if count > 0 {
                    let len = DragQueryFileW(hdrop, 0, None);
                    if len > 0 && len < 4096 {
                        let mut buf = vec![0u16; len as usize + 1];
                        let got = DragQueryFileW(hdrop, 0, Some(&mut buf));
                        if got > 0 {
                            picked = Some(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..got as usize])));
                        }
                    }
                }
                DragFinish(hdrop);
                if let Some(p) = picked {
                    import_skin_zip_and_activate(&p);
                }
                LRESULT(0)
            }
            WM_APP_DEBUG_MENU => {
                if let Some(a) = DEBUG_MENU.get(wp.0).and_then(|id| menu::parse_id(id, |_| false)) {
                    on_menu(a);
                    pump();
                }
                LRESULT(0)
            }
            WM_HOTKEY if wp.0 as i32 == roast::HOTKEY_ID => {
                roast::trigger();
                pump();
                LRESULT(0)
            }
            WM_COPYDATA => {
                // 外部事件（platform/ipc.rs）。处理了返回 1，发送方据此判断送到没有
                let cds = lp.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT;
                if cds.is_null() {
                    return LRESULT(0);
                }
                let c = &*cds;
                let n = c.cbData as usize;
                if c.lpData.is_null() || n == 0 || n > ipc::MAX_PAYLOAD {
                    return LRESULT(0);
                }
                let data = std::slice::from_raw_parts(c.lpData as *const u8, n);
                let Some(ev) = ipc::decode(c.dwData, data) else { return LRESULT(0) };
                if EXT_THROTTLE.with(|t| t.borrow_mut().allow(&ev, now_ms())) {
                    crate::core::log::log(&format!("external {:?} from {:?}", ev.kind, ev.source));
                    // WM_COPYDATA 是跨进程同步 SendMessage，可能重入 SetWindowPos/ShowWindow：走异步队列避免 RefCell 冲突丢事件
                    post_event(AppEvent::External(ev));
                }
                LRESULT(1)
            }
            WM_APP_SECOND => {
                // 再双击一次程序 = 把她叫到屏幕中间
                FS_HIDDEN.with(|c| c.set(false));
                with(|s| s.call_to_center());
                emit(AppEvent::SecondInstance);
                pump();
                menu::refresh();
                LRESULT(0)
            }
            WM_TIMER if wp.0 == menu::TRAY_CLICK_TIMER => {
                menu::tray_click_timer();
                LRESULT(0)
            }
            WM_APP_DEBUG_POPUP => {
                if wp.0 == 1 {
                    quick_panel::open();
                } else {
                    menu::popup();
                }
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_ID => {
                tick();
                LRESULT(0)
            }
            WM_DPICHANGED => {
                // 可能是在借着状态时（SetWindowPos 里）同步进来的，转一道 Post 再处理
                let _ = PostMessageW(Some(hwnd), WM_APP_DPI, WPARAM(wp.0 & 0xffff), LPARAM(0));
                LRESULT(0)
            }
            WM_APP_DPI => {
                let dpi = wp.0 as f32;
                if dpi > 0.0 {
                    let dpi = dpi / 96.0;
                    DPI_BITS.store(dpi.to_bits(), Ordering::Relaxed);
                    let user = crate::core::config::get().scale;
                    with(|s| s.set_scale(dpi * user));
                    rearm();
                }
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                quick_panel::hide();
                volume::hide();
                let dbl = msg == WM_LBUTTONDBLCLK;
                LEFT_DOWN.with(|d| d.set(true));
                let _ = SetCapture(hwnd);
                mouse(lp, |s, (x, y, sx, sy)| {
                    s.drag_off = (sx - s.x, sy - s.y);
                    s.dbl_pending = dbl;
                    MouseEv::Down { button: Button::Left, x, y, sx, sy }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                LEFT_DOWN.with(|d| d.set(false));
                let _ = ReleaseCapture();
                if let Some(ev) = with(|s| {
                    let (x, y, sx, sy) = s.mouse_pos(lp);
                    if std::mem::take(&mut s.dbl_pending) {
                        MouseEv::DoubleClick { x, y }
                    } else {
                        MouseEv::Up { button: Button::Left, x, y, sx, sy }
                    }
                }) {
                    emit(AppEvent::Mouse(ev));
                    pump();
                }
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                // 拖动中被 Alt+Tab / UAC / 弹窗抢走鼠标捕获：主动结束拖拽防止卡死
                if LEFT_DOWN.with(|d| d.replace(false)) {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    if let Some(ev) = with(|s| {
                        s.dbl_pending = false;
                        MouseEv::Up {
                            button: Button::Left,
                            x: (pt.x - s.x) as f32 / s.scale,
                            y: (pt.y - s.y) as f32 / s.scale,
                            sx: pt.x,
                            sy: pt.y,
                        }
                    }) {
                        emit(AppEvent::Mouse(ev));
                        pump();
                    }
                }
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                mouse(lp, |_, (x, y, sx, sy)| MouseEv::Down { button: Button::Right, x, y, sx, sy });
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                mouse(lp, |_, (x, y, sx, sy)| MouseEv::Up { button: Button::Right, x, y, sx, sy });
                // 普通右键呼出奶油风快捷面板；按住 Shift+右键仍可呼出原版系统菜单
                let shift = (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(
                    windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT.0 as i32,
                ) as u16
                    & 0x8000)
                    != 0;
                if shift {
                    quick_panel::hide();
                    menu::popup();
                } else {
                    quick_panel::toggle();
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                mouse(lp, |s, (x, y, sx, sy)| {
                    if !s.tracking {
                        s.tracking = true;
                        let mut t = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: s.hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut t);
                    }
                    MouseEv::Move { x, y, sx, sy }
                });
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp.0 >> 16) & 0xffff) as u16 as i16 as i32;
                // MK_CONTROL = 0x0008：按住 Ctrl 滚轮直接调桌宠音量，不触发摸头或翻气泡
                if (wp.0 & 0x0008) != 0 {
                    emit(AppEvent::Mouse(MouseEv::CtrlWheel { delta }));
                    pump();
                    return LRESULT(0);
                }
                let sx = (lp.0 & 0xffff) as u16 as i16 as i32;
                let sy = ((lp.0 >> 16) & 0xffff) as u16 as i16 as i32;
                if let Some(ev) = with(|s| MouseEv::Wheel { delta, x: (sx - s.x) as f32 / s.scale, y: (sy - s.y) as f32 / s.scale }) {
                    emit(AppEvent::Mouse(ev));
                    pump();
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                with(|s| s.tracking = false);
                emit(AppEvent::Mouse(MouseEv::Leave));
                pump();
                LRESULT(0)
            }
            WM_CLOSE => {
                do_quit();
                LRESULT(0)
            }
            WM_SHOWWINDOW => {
                let showing = wp.0 != 0;
                if showing {
                    with(|s| s.next_frame = now_ms());
                }
                rearm_with(Some(showing));
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            // 系统睡眠/醒来：睡眠时停帧定时器；醒来或改时间时立刻重排并补发错过的备忘
            WM_POWERBROADCAST => {
                const PBT_APMSUSPEND: usize = 0x0004;
                const PBT_APMRESUMESUSPEND: usize = 0x0007;
                const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
                match wp.0 {
                    PBT_APMSUSPEND => SUSPENDED.with(|c| c.set(true)),
                    PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC => {
                        SUSPENDED.with(|c| c.set(false));
                        with(|s| s.next_frame = now_ms());
                    }
                    _ => {}
                }
                MEMO_NEXT.with(|m| m.set(0));
                rearm();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_TIMECHANGE => {
                MEMO_NEXT.with(|m| m.set(0));
                rearm();
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_ENDSESSION if wp.0 != 0 => {
                // 关机/注销：存档
                do_quit();
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
