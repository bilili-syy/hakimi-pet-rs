//! 快捷面板消息处理、左右键交互、音量滑块拖拽与临时子菜单弹出。
use super::*;

fn apply_slider_drag(kind: DragSlider, lx: f32, commit_disk: bool) {
    let pct = slider_pos_to_pct(lx);
    let val = pct as f32 / 100.0;
    let upd = |c: &mut config::Config| {
        match kind {
            DragSlider::Voice => c.tts.volume = val,
            DragSlider::Music => c.tts.music_volume = val,
            DragSlider::None => {}
        }
        if pct > 0 && c.tts.muted {
            c.tts.muted = false;
        }
    };
    if commit_disk {
        config::update(upd);
        super::super::menu::refresh();
        super::super::settings::sync_external_volume();
    } else {
        config::update_in_memory(upd);
        PANEL.with(|c| {
            if let Some(p) = c.borrow_mut().as_mut() {
                p.dirty_disk = true;
            }
        });
    }
    crate::services::audio::apply_config_volume();
    repaint_self();
}

fn toggle_mute() {
    let c = config::update(|cfg| cfg.tts.muted = !cfg.tts.muted);
    if c.tts.muted {
        crate::services::tts::cancel_active();
    }
    crate::services::audio::apply_config_volume();
    super::super::menu::refresh();
    super::super::settings::sync_external_volume();
    repaint_self();
}

fn popup_temp_menu(hwnd: HWND, items: &[(&str, &str)]) {
    let m = Menu::new();
    for (id, text) in items {
        if id.is_empty() {
            let _ = m.append(&PredefinedMenuItem::separator());
        } else {
            let _ = m.append(&MenuItem::with_id(*id, *text, true, None));
        }
    }
    SUBMENU_OPEN.with(|s| s.set(true));
    unsafe {
        m.show_context_menu_for_hwnd(hwnd.0 as isize, None);
    }
    SUBMENU_OPEN.with(|s| s.set(false));
}

fn handle_left_click(hwnd: HWND, part: Part) {
    match part {
        Part::None | Part::VoiceSlider | Part::MusicSlider => {}
        Part::CloseBtn => hide(),
        Part::RoleBtn => {
            SUBMENU_OPEN.with(|s| s.set(true));
            super::super::skin_menu::popup(hwnd);
            SUBMENU_OPEN.with(|s| s.set(false));
            repaint_self();
        }
        Part::Action(idx) => match idx {
            0 => {
                hide();
                super::super::push_menu_id("chat");
            }
            1 => {
                hide();
                super::super::push_menu_id("feed");
            }
            2 => {
                hide();
                super::super::push_menu_id("honey");
            }
            3 => {
                hide();
                super::super::push_menu_id("game");
            }
            4 => {
                hide();
                super::super::push_menu_id("dance:");
            }
            5 => {
                hide();
                super::super::push_menu_id("climb");
            }
            6 => {
                if super::super::pomodoro_left().is_some() {
                    super::super::push_menu_id("pomo:stop");
                    repaint_self();
                } else {
                    hide();
                    super::super::push_menu_id("pomo:25");
                }
            }
            7 => {
                let cfg = config::get();
                if !cfg.screen_roast {
                    hide();
                    super::super::settings::open(2);
                } else if let Some(why) = super::super::roast::blocked() {
                    hide();
                    super::super::post_event(AppEvent::RoastNote(format!("看屏吐槽现在用不了喵（{why}）")));
                } else {
                    hide();
                    super::super::push_menu_id("roast");
                }
            }
            _ => {}
        },
        Part::ClearOutfit => {
            super::super::trigger_action(MenuAction::ClearOutfit);
            repaint_self();
        }
        Part::Wardrobe(idx) => {
            let (key, _, _) = WARDROBE[idx];
            if let Some(acc) = key.strip_prefix("outfit:") {
                let on = !config::get().outfit.iter().any(|x| x == acc);
                super::super::trigger_action(MenuAction::Outfit(acc.to_string(), on));
            } else {
                if skin::active().is_some() {
                    super::super::trigger_action(MenuAction::Costume("skin:hakimi".into()));
                }
                super::super::trigger_action(MenuAction::Costume(key.to_string()));
            }
            repaint_self();
        }
        Part::MuteBtn => toggle_mute(),
        Part::Footer(idx) => match idx {
            0 => {
                hide();
                super::super::settings::open(3);
            }
            1 => {
                hide();
                super::super::push_menu_id("checkin");
            }
            2 => {
                hide();
                super::super::push_menu_id("weather");
            }
            3 => {
                hide();
                super::super::push_menu_id("status");
            }
            4 => {
                hide();
                super::super::push_menu_id("settings");
            }
            5 => {
                hide();
                super::super::push_menu_id("visible");
            }
            6 => {
                hide();
                super::super::menu::popup();
            }
            _ => {}
        },
    }
}

fn handle_right_click(hwnd: HWND, part: Part) {
    match part {
        Part::Action(1) => {
            hide();
            super::super::push_menu_id("feednow");
        }
        Part::Action(4) => {
            let mut list: Vec<(String, String)> = crate::behavior::dance::SCORES
                .iter()
                .map(|s| (format!("dance:{}", s.id), format!("{} {}（{} 秒）", s.icon, s.name, s.secs as u32)))
                .collect();
            list.push((String::new(), String::new()));
            list.push(("dance:".into(), "🎲 随便跳一支".into()));
            list.push((format!("dance:{}", crate::behavior::dance::SONG_ID), "🎵 跟着我的歌跳（songs 文件夹）".into()));
            list.push((format!("dance:{}", crate::behavior::dance::LISTEN_ID), "🎧 跟着正在放的歌跳".into()));
            list.push(("song".into(), "🎤 唱哈基米之歌".into()));
            list.push(("songdir".into(), "📂 打开放歌的文件夹".into()));
            let refs: Vec<(&str, &str)> = list.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
            popup_temp_menu(hwnd, &refs);
            hide();
        }
        Part::Action(5) => {
            popup_temp_menu(
                hwnd,
                &[
                    ("climb", "🧗 爬到当前窗口上"),
                    ("center", "📍 叫她到屏幕中间"),
                    ("walk", "🚶 去溜达"),
                    ("sleep", "💤 去睡觉"),
                ],
            );
            hide();
        }
        Part::Action(6) => {
            popup_temp_menu(
                hwnd,
                &[
                    ("pomo:15", "🍅 15 分钟"),
                    ("pomo:25", "🍅 25 分钟"),
                    ("pomo:45", "🍅 45 分钟"),
                    ("", ""),
                    ("pomo:stop", "⏹ 结束番茄钟"),
                ],
            );
            hide();
        }
        Part::Footer(3) => {
            hide();
            super::super::settings::open(4);
        }
        _ => {
            hide();
            super::super::menu::popup();
        }
    }
}

pub(super) unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let coords = || {
        let s = PANEL.with(|c| c.borrow().as_ref().map(|p| p.scale).unwrap_or(1.0));
        let cx = (lp.0 & 0xffff) as u16 as i16 as f32 / s;
        let cy = ((lp.0 >> 16) & 0xffff) as u16 as i16 as f32 / s;
        (cx, cy)
    };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            unsafe { paint::paint(hwnd) };
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let clickable = PANEL.with(|c| {
                c.borrow()
                    .as_ref()
                    .is_some_and(|p| p.hover != Part::None || p.drag != DragSlider::None)
            });
            unsafe {
                let cur = LoadCursorW(None, if clickable { IDC_HAND } else { IDC_ARROW }).unwrap_or_default();
                SetCursor(Some(cur));
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            let (lx, ly) = coords();
            let has_outfit = !config::get().outfit.is_empty();
            let drag = PANEL.with(|c| {
                let mut g = c.borrow_mut();
                let Some(p) = g.as_mut() else { return DragSlider::None };
                if !p.tracking_leave {
                    p.tracking_leave = true;
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }
                let next_hover = part_at(lx, ly, has_outfit);
                if next_hover != p.hover {
                    p.hover = next_hover;
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                p.drag
            });
            if drag != DragSlider::None {
                apply_slider_drag(drag, lx, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE_U32 => {
            PANEL.with(|c| {
                if let Some(p) = c.borrow_mut().as_mut() {
                    p.tracking_leave = false;
                    if p.hover != Part::None {
                        p.hover = Part::None;
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (lx, ly) = coords();
            let has_outfit = !config::get().outfit.is_empty();
            let hit = part_at(lx, ly, has_outfit);
            match hit {
                Part::VoiceSlider => {
                    PANEL.with(|c| {
                        if let Some(p) = c.borrow_mut().as_mut() {
                            p.drag = DragSlider::Voice;
                        }
                    });
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    apply_slider_drag(DragSlider::Voice, lx, false);
                }
                Part::MusicSlider => {
                    PANEL.with(|c| {
                        if let Some(p) = c.borrow_mut().as_mut() {
                            p.drag = DragSlider::Music;
                        }
                    });
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                    apply_slider_drag(DragSlider::Music, lx, false);
                }
                other => handle_left_click(hwnd, other),
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (lx, _) = coords();
            let drag = PANEL.with(|c| {
                c.borrow_mut()
                    .as_mut()
                    .map(|p| std::mem::replace(&mut p.drag, DragSlider::None))
                    .unwrap_or(DragSlider::None)
            });
            if drag != DragSlider::None {
                unsafe {
                    let _ = ReleaseCapture();
                }
                apply_slider_drag(drag, lx, true);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (lx, ly) = coords();
            let has_outfit = !config::get().outfit.is_empty();
            let hit = part_at(lx, ly, has_outfit);
            handle_right_click(hwnd, hit);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            PANEL.with(|c| {
                if let Some(p) = c.borrow_mut().as_mut() {
                    p.drag = DragSlider::None;
                }
            });
            flush_if_dirty();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xffff) as u16 as i16 as i32;
            let mut pt = POINT {
                x: (lp.0 & 0xffff) as u16 as i16 as i32,
                y: ((lp.0 >> 16) & 0xffff) as u16 as i16 as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let s = PANEL.with(|c| c.borrow().as_ref().map(|p| p.scale).unwrap_or(1.0));
            let ly = pt.y as f32 / s;
            // 在音乐滑块区域滚轮单调音乐，在语音滑块区域单调语音，在其它区域同时调两路
            let target = if (ROW_MUSIC_Y - 11.0..=ROW_MUSIC_Y + 14.0).contains(&ly) {
                DragSlider::Music
            } else if (ROW_VOICE_Y - 14.0..=ROW_VOICE_Y + 11.0).contains(&ly) {
                DragSlider::Voice
            } else {
                DragSlider::None
            };
            config::update(|cfg| match target {
                DragSlider::Music => {
                    let next = step_pct(cfg.tts.music_pct(), delta);
                    cfg.tts.music_volume = next as f32 / 100.0;
                    if delta > 0 && next > 0 {
                        cfg.tts.muted = false;
                    }
                }
                DragSlider::Voice => {
                    let next = step_pct(cfg.tts.voice_pct(), delta);
                    cfg.tts.volume = next as f32 / 100.0;
                    if delta > 0 && next > 0 {
                        cfg.tts.muted = false;
                    }
                }
                DragSlider::None => {
                    let nv = step_pct(cfg.tts.voice_pct(), delta);
                    let nm = step_pct(cfg.tts.music_pct(), delta);
                    cfg.tts.volume = nv as f32 / 100.0;
                    cfg.tts.music_volume = nm as f32 / 100.0;
                    if delta > 0 && (nv > 0 || nm > 0) {
                        cfg.tts.muted = false;
                    }
                }
            });
            crate::services::audio::apply_config_volume();
            super::super::menu::refresh();
            super::super::settings::sync_external_volume();
            repaint_self();
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            if vk == VK_ESCAPE.0 {
                hide();
            } else if vk == VK_SPACE.0 || vk == b'M' as u16 {
                toggle_mute();
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wp.0 & 0xffff) == WA_INACTIVE_U16 && is_visible() && !SUBMENU_OPEN.with(|s| s.get()) {
                hide();
            }
            LRESULT(0)
        }
        WM_DPICHANGED_U32 => {
            if is_visible() {
                place_near_pet(hwnd);
                repaint_self();
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}
