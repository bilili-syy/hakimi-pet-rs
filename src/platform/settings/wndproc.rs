//! 设置窗口消息处理（`wndproc`）与控件命令分发（`on_command`）。
use super::*;

pub(super) fn on_command(hwnd: HWND, id: i32, code: u32) {
    match (id, code) {
        (ID_LIST, LBN_SELCHANGE) => {
            with(|d| {
                let i = send(d.c(ID_LIST), LB_GETCURSEL, 0, 0).clamp(0, (PAGES.len() - 1) as isize) as u8;
                d.show_page(i);
            });
        }
        (ID_PROVIDER, CBN_SELCHANGE) => on_provider_changed(),
        (ID_KEY_SHOW, 0) | (ID_TTS_KEY_SHOW, 0) => {
            with(|d| {
                let (edit, chk) = if id == ID_KEY_SHOW { (ID_KEY, ID_KEY_SHOW) } else { (ID_TTS_KEY, ID_TTS_KEY_SHOW) };
                let e = d.c(edit);
                send(e, EM_SETPASSWORDCHAR, if checked(d.c(chk)) { 0 } else { PASSWORD_DOT }, 0);
                unsafe {
                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(e), None, true);
                }
            });
        }
        (ID_KEY_LINK, 0) => {
            if let Some(url) = with(|d| PRESETS[d.preset].key_url)
                && !url.is_empty()
            {
                super::super::sys::open_url(url);
            }
        }
        (ID_TTS_LINK, 0) => super::super::sys::open_url(MIMO_KEY_URL),
        (ID_TEST, 0) => start_test(),
        (ID_UPDATE, 0) => start_update(hwnd),
        (ID_PLAY, 0) => start_play(),
        (ID_TTS_ON, 0) | (ID_MODE, CBN_SELCHANGE) => {
            with(|d| d.update_tts_enable());
        }
        (ID_MUTE, 0) => {
            with(|d| d.preview_live_volume());
        }
        (ID_MOYU, 0) => {
            with(|d| d.update_moyu_enable());
        }
        (ID_ROAST, 0) => {
            with(|d| d.update_roast());
        }
        (ID_CODING_HOOK, 0) => {
            let currently_on = crate::services::coding_hooks::status().any_installed();
            let res = if currently_on {
                crate::services::coding_hooks::uninstall()
            } else {
                crate::services::coding_hooks::install()
            };
            with(|d| match res {
                Ok(_) => d.update_coding_hooks(None),
                Err(e) => d.update_coding_hooks(Some(&e)),
            });
        }
        (ID_DATADIR, 0) => menu("datadir"),
        (ID_RAWFILE, 0) => menu("settings:file"),
        (ID_FORGET, 0) => {
            if msgbox(hwnd, "确定清空和哈基米的聊天记录吗？清空后她就不记得之前聊过什么了。", MB_YESNO | MB_ICONQUESTION) == IDYES.0 {
                menu("forget");
            }
        }
        (ID_CLEAN_LEGACY, 0) => on_clean_legacy(hwnd),
        (ID_RELOAD, 0) => {
            let c = config::reload();
            if let Some(pet) = super::super::main_hwnd() {
                super::super::roast::sync_hotkey(pet);
            }
            let a = super::super::sys::is_autostart();
            with(|d| {
                d.orig = (*c).clone();
                d.orig_autostart = a;
                d.fill(&c, a);
            });
            menu("settings:reload");
        }
        (ID_DEFAULTS, 0) => {
            if msgbox(hwnd, "把这里的设置都恢复成默认值吗？（API Key 会保留；点「保存」后才生效）", MB_YESNO | MB_ICONQUESTION) == IDYES.0 {
                with(|d| {
                    let cur = d.collect().map(|x| x.0).unwrap_or_else(|_| d.orig.clone());
                    let def = Config {
                        api_key: cur.api_key,
                        tts: config::TtsConfig { api_key: cur.tts.api_key, ..Default::default() },
                        ..Default::default()
                    };
                    d.fill(&def, false);
                });
            }
        }
        (ID_MEMO_LIST, LBN_SELCHANGE) => {
            with(|d| d.memo_pick());
        }
        (ID_MEMO_LIST, LBN_DBLCLK) => {
            let hit_item = with(|d| {
                if d.memo_ids.is_empty() {
                    return false;
                }
                let list = d.c(ID_MEMO_LIST);
                let pos = unsafe { windows::Win32::UI::WindowsAndMessaging::GetMessagePos() };
                let mut pt = windows::Win32::Foundation::POINT {
                    x: (pos & 0xffff) as i16 as i32,
                    y: ((pos >> 16) & 0xffff) as i16 as i32,
                };
                let _ = unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(list, &mut pt) };
                let lp = ((pt.y as u16 as usize) << 16) | (pt.x as u16 as usize);
                let res = send(list, 0x01A9 /* LB_ITEMFROMPOINT */, 0, lp as isize) as usize;
                let outside = ((res >> 16) & 0xffff) != 0;
                let idx = res & 0xffff;
                !outside && idx < d.memo_ids.len()
            })
            .unwrap_or(false);
            if hit_item {
                with(|d| d.memo_pick());
                memo_done_selected(hwnd);
            }
        }
        (ID_MEMO_DATE, EN_CHANGE) | (ID_MEMO_TIME, EN_CHANGE) | (ID_MEMO_REPEAT, CBN_SELCHANGE) => {
            with(|d| d.memo_preview_when());
        }
        (ID_MEMO_NEW, 0) => {
            with(|d| {
                d.memo_clear_form();
                d.memo_msg("");
                unsafe {
                    let _ = SetFocus(Some(d.c(ID_MEMO_TEXT)));
                }
            });
        }
        (ID_MEMO_SAVE, 0) => memo_save_ui(hwnd),
        (ID_MEMO_DONE, 0) => memo_done_selected(hwnd),
        (ID_MEMO_DEL, 0) => memo_del_selected(hwnd),
        (id, 0) if (ID_REPORT_MEM0..ID_REPORT_MEM0 + report_page::REPORT_MEMS as i32).contains(&id) => {
            with(|d| d.report_update_preview());
        }
        (ID_REPORT_MAKE, 0) => report_page::report_make(),
        (ID_REPORT_OPEN, 0) => {
            let d = super::super::report::dir();
            let _ = std::fs::create_dir_all(&d);
            super::super::open_path(&d);
        }
        (ID_MEMO_CLEAR, 0) => {
            menu("memo:clear");
            with(|d| d.memo_msg("已清掉做完的"));
            unsafe { windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(hwnd), 2, 50, None); }
        }
        (IDOK, 0) => {
            // 备忘录页在输入框里按回车 = 添加/保存这条，不是保存设置并关窗
            let in_memo = with(|d| {
                let f = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() };
                d.page == 4 && [ID_MEMO_TEXT, ID_MEMO_DATE, ID_MEMO_TIME].iter().any(|i| d.c(*i) == f)
            })
            .unwrap_or(false);
            if in_memo { memo_save_ui(hwnd) } else { save(hwnd) }
        }
        (IDCANCEL, 0) => close(hwnd, false),
        _ => {}
    }
}

pub(super) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COMMAND => {
                let id = (wp.0 & 0xffff) as i32;
                let code = ((wp.0 >> 16) & 0xffff) as u32;
                // 输入框聚焦/失焦：只重画该输入框的外框区域（避免整窗闪烁）
                if (code == EN_SETFOCUS || code == EN_KILLFOCUS) && is_edit(HWND(lp.0 as *mut _)) {
                    let target = HWND(lp.0 as *mut _);
                    let rect = with(|d| {
                        d.frames.iter().find(|(_, h, _)| *h == target).map(|(r, _, _)| RECT {
                            left: d.px(r[0]) - 2,
                            top: d.px(r[1]) - 2,
                            right: d.px(r[0] + r[2]) + 2,
                            bottom: d.px(r[1] + r[3]) + 2,
                        })
                    })
                    .flatten();
                    match rect {
                        Some(rc) => { let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(hwnd), Some(&rc), true); }
                        None => repaint(hwnd),
                    }
                }
                on_command(hwnd, id, code);
                LRESULT(0)
            }
            WM_HSCROLL => {
                with(|d| {
                    d.update_volume_label();
                    d.preview_live_volume();
                });
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT => ctl_color(HDC(wp.0 as *mut _), HWND(lp.0 as *mut _)),
            WM_CTLCOLORLISTBOX => {
                // 导航栏用栏底色；组合框弹出的下拉列表用白底
                let lb = HWND(lp.0 as *mut _);
                let nav = windows::Win32::UI::WindowsAndMessaging::GetDlgCtrlID(lb) == ID_LIST;
                let hdc = HDC(wp.0 as *mut _);
                SetTextColor(hdc, TEXT);
                SetBkColor(hdc, if nav { SIDE } else { FIELD });
                LRESULT(if nav { SIDE_BRUSH.with(|b| b.get()) } else { FIELD_BRUSH.with(|b| b.get()) })
            }
            WM_ERASEBKGND => {
                paint_bg(hwnd, HDC(wp.0 as *mut _));
                LRESULT(1)
            }
            WM_DRAWITEM => {
                if let Some(di) = (lp.0 as *const windows::Win32::UI::Controls::DRAWITEMSTRUCT).as_ref() {
                    draw_item(di);
                }
                LRESULT(1)
            }
            WM_SETCURSOR => {
                let over = HWND(wp.0 as *mut _);
                let id = windows::Win32::UI::WindowsAndMessaging::GetDlgCtrlID(over);
                if id == ID_KEY_LINK || id == ID_TTS_LINK {
                    if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(c));
                    }
                    return LRESULT(1);
                }
                if over != hwnd && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(over).as_bool() {
                    let mut cls = [0u16; 16];
                    let n = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(over, &mut cls).max(0) as usize;
                    let st = windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(
                        over,
                        windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
                    ) as u32;
                    if String::from_utf16_lossy(&cls[..n]).eq_ignore_ascii_case("Button") && (st & 0x0F) == BS_OWNERDRAW {
                        if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                            SetCursor(Some(c));
                        }
                        return LRESULT(1);
                    }
                }
                if over == hwnd {
                    let mut pt = windows::Win32::Foundation::POINT::default();
                    if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok()
                        && windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt).as_bool()
                    {
                        let in_edit_frame = with(|d| {
                            d.frames.iter().any(|(r, h, p)| {
                                (*p == 0 || *p == d.page)
                                    && is_edit(*h)
                                    && windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(*h).as_bool()
                                    && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(*h).as_bool()
                                    && pt.x >= d.px(r[0])
                                    && pt.x < d.px(r[0] + r[2])
                                    && pt.y >= d.px(r[1])
                                    && pt.y < d.px(r[1] + r[3])
                            })
                        })
                        .unwrap_or(false);
                        if in_edit_frame {
                            if let Ok(c) = LoadCursorW(None, windows::Win32::UI::WindowsAndMessaging::IDC_IBEAM) {
                                SetCursor(Some(c));
                            }
                            return LRESULT(1);
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            0x0201 /* WM_LBUTTONDOWN */ => {
                let x = (lp.0 & 0xffff) as i16 as i32;
                let y = ((lp.0 >> 16) & 0xffff) as i16 as i32;
                let hit_edit = with(|d| {
                    d.frames
                        .iter()
                        .find(|(r, h, p)| {
                            (*p == 0 || *p == d.page)
                                && is_edit(*h)
                                && windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(*h).as_bool()
                                && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(*h).as_bool()
                                && x >= d.px(r[0])
                                && x < d.px(r[0] + r[2])
                                && y >= d.px(r[1])
                                && y < d.px(r[1] + r[3])
                        })
                        .map(|(_, h, _)| *h)
                })
                .flatten();
                if let Some(e) = hit_edit {
                    let _ = SetFocus(Some(e));
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_RESULT => {
                on_results();
                LRESULT(0)
            }
            WM_TIMER => {
                if wp.0 == 2 {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(Some(hwnd), 2);
                }
                with(|d| {
                    if d.page == 4 && (wp.0 == 2 || crate::core::memo::version() != d.memo_ver) {
                        d.memo_refresh();
                    }
                });
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let dpi = (wp.0 & 0xffff) as f32;
                if let Some(r) = (lp.0 as *const RECT).as_ref() {
                    let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                if dpi > 0.0 {
                    with(|d| d.relayout(dpi / 96.0));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                close(hwnd, true);
                LRESULT(0)
            }
            WM_DESTROY => {
                HWND_ATOMIC.store(0, Ordering::Release);
                let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(Some(hwnd), 1);
                let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(Some(hwnd), 2);
                RESULTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
                if let Some(h) = super::super::main_hwnd()
                    && windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(h).as_bool()
                    && !super::super::is_chat_open()
                {
                    let _ = SetFocus(Some(h));
                }
                LRESULT(0)
            }
            WM_NCDESTROY => {
                // 所有子控件都已销毁后再释放字体、图标和画刷，杜绝子控件使用已销毁的 GDI 句柄
                let d = DLG.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
                if let Some(d) = d {
                    Dlg::delete_fonts([d.font, d.bold, d.link, d.nav, d.nav_bold]);
                    if let Some(i) = d.icon {
                        let _ = DestroyIcon(i);
                    }
                }
                for b in [BRUSH.with(|b| b.replace(0)), SIDE_BRUSH.with(|b| b.replace(0)), FIELD_BRUSH.with(|b| b.replace(0))] {
                    if b != 0 {
                        let _ = DeleteObject(HGDIOBJ(b as *mut _));
                    }
                }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
