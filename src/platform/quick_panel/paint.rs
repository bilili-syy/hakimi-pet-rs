//! 快捷面板抗锯齿图形层与 Win32 GDI 文字绘制。
use super::*;

fn active_role_short() -> String {
    match skin::active() {
        None => "哈基米".into(),
        Some(s) => {
            let name = s.display_name();
            let mut out: String = name.chars().take(5).collect();
            if name.chars().count() > 5 {
                out.push('…');
            }
            out
        }
    }
}

/// 生成抗锯齿图形与矢量图标层（纯内存 `Pixmap`，同时支持无窗口单测验证）
pub(super) fn render_shapes_pixmap(
    size: (u32, u32),
    s: f32,
    hover: Part,
    drag: DragSlider,
    cfg: &config::Config,
    custom_skin: bool,
    pomo_running: bool,
) -> Option<Pixmap> {
    let (w, h) = size;
    let mut pm = Pixmap::new(w.max(1), h.max(1))?;
    pm.fill(rgba(BG_RGB, 1.0));
    let xf = Transform::from_scale(s, s);

    // 卡片外边框
    fill_rrect(&mut pm, [0.0, 0.0, PANEL_W, PANEL_H], 15.0, BG_RGB, Some((BORDER_RGB, 1.6)), xf);

    // 标题栏：猫爪图标 + 角色胶囊 + 关闭钮
    draw_icon(&mut pm, PanelIcon::Paw, 25.0, 23.0, s, 1.0);

    let rr = role_rect();
    let role_hot = hover == Part::RoleBtn;
    fill_rrect(
        &mut pm,
        rr,
        12.0,
        if role_hot { CHIP_HOT_BG } else { CHIP_BG },
        Some((CHIP_BORDER, 1.0)),
        xf,
    );
    draw_icon(&mut pm, PanelIcon::RoleMask, rr[0] + 16.0, rr[1] + rr[3] * 0.5, s, 0.85);

    let cr = close_rect();
    if hover == Part::CloseBtn {
        fill_rrect(&mut pm, cr, 7.0, CLOSE_HOT_BG, None, xf);
    }

    hline(&mut pm, PAD_X, PANEL_W - PAD_X, 43.0, DIVIDER_RGB, 1.0, xf);

    // 第一区：2×4 常用互动网格
    let icons = [
        PanelIcon::Chat,
        PanelIcon::Fish,
        PanelIcon::Honey,
        PanelIcon::Teaser,
        PanelIcon::Dance,
        PanelIcon::Climb,
        PanelIcon::Pomo,
        PanelIcon::Roast,
    ];
    for (i, ico) in icons.iter().enumerate() {
        let r = action_rect(i);
        let hot = hover == Part::Action(i);
        let active_pomo = i == 6 && pomo_running;
        let (fill_c, border_c, bw) = if hot {
            (TILE_HOT_BG, TILE_HOT_BORDER, 1.8)
        } else if active_pomo {
            (0xfff2ee, 0xef5350, 1.5)
        } else {
            (TILE_BG, TILE_BORDER, 1.0)
        };
        fill_rrect(&mut pm, r, 10.0, fill_c, Some((border_c, bw)), xf);
        draw_icon(&mut pm, *ico, r[0] + r[2] * 0.5, r[1] + 17.5, s, 1.0);
    }

    // 第二区：2×5 衣橱胶囊
    if !cfg.outfit.is_empty() {
        let clr = clear_outfit_rect();
        let chot = hover == Part::ClearOutfit;
        fill_rrect(&mut pm, clr, 9.0, if chot { CHIP_HOT_BG } else { FOOT_BG }, None, xf);
    }
    let cur_costume = costume::normalize(&cfg.costume);
    for (i, (key, _, dot_rgb)) in WARDROBE.iter().enumerate() {
        let r = wardrobe_rect(i);
        let active = if let Some(acc) = key.strip_prefix("outfit:") {
            cfg.outfit.iter().any(|x| x == acc)
        } else {
            !custom_skin && cur_costume == *key
        };
        let hot = hover == Part::Wardrobe(i);
        let (fill_c, stroke_c, dot_c) = if active {
            (if hot { ACCENT_HOT_RGB } else { ACCENT_RGB }, None, 0xffffff)
        } else {
            (
                if hot { CHIP_HOT_BG } else { CHIP_BG },
                Some((CHIP_BORDER, 1.0)),
                *dot_rgb,
            )
        };
        fill_rrect(&mut pm, r, 11.5, fill_c, stroke_c, xf);
        fill_circle(&mut pm, r[0] + 10.5, r[1] + r[3] * 0.5, 3.3, dot_c, None, xf);
    }

    hline(&mut pm, PAD_X, PANEL_W - PAD_X, 254.0, DIVIDER_RGB, 1.0, xf);

    // 第三区：独立音量
    let muted = cfg.tts.muted;
    let mr = mute_rect();
    let mhot = hover == Part::MuteBtn;
    let (m_fill, m_stroke) = if muted {
        (if mhot { ACCENT_HOT_RGB } else { ACCENT_RGB }, None)
    } else {
        (if mhot { CHIP_HOT_BG } else { CHIP_BG }, Some((CHIP_BORDER, 1.0)))
    };
    fill_rrect(&mut pm, mr, 10.5, m_fill, m_stroke, xf);

    draw_icon(&mut pm, PanelIcon::Speaker(muted), 23.0, ROW_VOICE_Y, s, 0.84);
    draw_icon(&mut pm, PanelIcon::MusicNote(muted), 23.0, ROW_MUSIC_Y, s, 0.84);

    let draw_bar = |pm: &mut Pixmap, row_y: f32, pct: u8, active: bool| {
        let th = 5.6;
        let span = SLIDER_X1 - SLIDER_X0;
        fill_rrect(pm, [SLIDER_X0, row_y - th * 0.5, span, th], 2.8, TRACK_BG_RGB, None, xf);
        let fill_w = span * (pct as f32 / 100.0).clamp(0.0, 1.0);
        let bar_c = if muted { MUTED_RGB } else { ACCENT_RGB };
        if fill_w >= 2.0 {
            fill_rrect(pm, [SLIDER_X0, row_y - th * 0.5, fill_w.max(th), th], 2.8, bar_c, None, xf);
        }
        let rad = if active { 7.2 } else { 6.3 };
        fill_circle(pm, SLIDER_X0 + fill_w, row_y, rad, 0xffffff, Some((bar_c, 2.0)), xf);
    };
    draw_bar(
        &mut pm,
        ROW_VOICE_Y,
        cfg.tts.voice_pct(),
        drag == DragSlider::Voice || hover == Part::VoiceSlider,
    );
    draw_bar(
        &mut pm,
        ROW_MUSIC_Y,
        cfg.tts.music_pct(),
        drag == DragSlider::Music || hover == Part::MusicSlider,
    );

    hline(&mut pm, PAD_X, PANEL_W - PAD_X, 329.0, DIVIDER_RGB, 1.0, xf);

    // 第四区：底部 7 个工具胶囊
    for i in 0..7 {
        let fr = footer_rect(i);
        let fhot = hover == Part::Footer(i);
        fill_rrect(&mut pm, fr, 8.0, if fhot { FOOT_HOT_BG } else { FOOT_BG }, None, xf);
    }

    Some(pm)
}

unsafe fn draw_txt(hdc: HDC, r: [f32; 4], s: f32, text: &str, color: u32, flags: DRAW_TEXT_FORMAT) {
    let mut rc = RECT {
        left: (r[0] * s).round() as i32,
        top: (r[1] * s).round() as i32,
        right: ((r[0] + r[2]) * s).round() as i32,
        bottom: ((r[1] + r[3]) * s).round() as i32,
    };
    let w = wide(text);
    // SAFETY: 调用方保证 `hdc` 为有效的 GDI 绘制上下文，`rc` 与临时 UTF-16 切片在调用期间存活。
    unsafe {
        SetTextColor(hdc, cref(color));
        DrawTextW(hdc, &mut w.clone()[..w.len() - 1], &mut rc, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
    }
}

pub(super) unsafe fn paint(hwnd: HWND) {
    // SAFETY: 仅在 `WM_PAINT` 中调用；`BeginPaint`/`EndPaint` 成对匹配，兼容 DC/位图/画笔均在本函数内恢复旧对象后释放，字体句柄在重绘期间保持有效。
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let rc = win::client_rect(hwnd);
        let (w, h) = ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));

        let mem_dc = CreateCompatibleDC(Some(hdc));
        let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem_dc, HGDIOBJ(mem_bmp.0));

        let (s, font, bold, title_bold, small, small_bold, hover, drag) = PANEL.with(|c| {
            c.borrow()
                .as_ref()
                .map(|p| (p.scale, p.font, p.bold, p.title_bold, p.small, p.small_bold, p.hover, p.drag))
                .unwrap_or((
                    1.0,
                    HFONT::default(),
                    HFONT::default(),
                    HFONT::default(),
                    HFONT::default(),
                    HFONT::default(),
                    Part::None,
                    DragSlider::None,
                ))
        });

        let cfg = config::get();
        let custom_skin = skin::active().is_some();
        let pomo_left = super::super::pomodoro_left();
        let chat_busy = super::super::chat::is_busy();
        let pending_memos = memo::pending().len();

        if let Some(pm) = render_shapes_pixmap((w as u32, h as u32), s, hover, drag, &cfg, custom_skin, pomo_left.is_some()) {
            blit_pixmap_to_dc(mem_dc, &pm);
        }

        SetBkMode(mem_dc, TRANSPARENT);

        // 标题与角色名
        let old_f = SelectObject(mem_dc, HGDIOBJ(title_bold.0));
        draw_txt(mem_dc, [38.0, 9.0, 144.0, 28.0], s, "哈基米快捷面板", TEXT_RGB, DT_LEFT);

        SelectObject(mem_dc, HGDIOBJ(small_bold.0));
        let role_txt = format!("{} ▾", active_role_short());
        let rr = role_rect();
        draw_txt(mem_dc, [rr[0] + 24.0, rr[1], rr[2] - 28.0, rr[3]], s, &role_txt, TEXT_RGB, DT_CENTER);

        // 右上角 ×
        let cr = close_rect();
        let close_fg = if hover == Part::CloseBtn { CLOSE_HOT_FG } else { CLOSE_IDLE_FG };
        let pen = CreatePen(PS_SOLID, (1.7 * s).round().max(1.0) as i32, cref(close_fg));
        let old_pen = SelectObject(mem_dc, HGDIOBJ(pen.0));
        let cx = ((cr[0] + cr[2] * 0.5) * s).round() as i32;
        let cy = ((cr[1] + cr[3] * 0.5) * s).round() as i32;
        let d = (4.2 * s).round() as i32;
        let _ = MoveToEx(mem_dc, cx - d, cy - d, None);
        let _ = LineTo(mem_dc, cx + d + 1, cy + d + 1);
        let _ = MoveToEx(mem_dc, cx + d, cy - d, None);
        let _ = LineTo(mem_dc, cx - d - 1, cy + d + 1);
        SelectObject(mem_dc, old_pen);
        let _ = DeleteObject(HGDIOBJ(pen.0));

        // 第一区分组名 + 8 格文字
        SelectObject(mem_dc, HGDIOBJ(small_bold.0));
        draw_txt(mem_dc, [PAD_X, 47.0, INNER_W, 16.0], s, "常用互动（一键直达 · 右键跳舞/番茄钟选档）", SUB_RGB, DT_LEFT);

        let pomo_label = match pomo_left {
            Some(m) => format!("专注 {m}m"),
            None => "番茄钟".into(),
        };
        let roast_label = if !cfg.screen_roast { "看屏(开启)" } else { "看屏吐槽" };
        let tile_labels: [&str; 8] = [
            if chat_busy { "停止等待" } else { "聊聊天" },
            "扔鱼干",
            "喂蜂蜜",
            "逗猫棒",
            "跳支舞",
            "爬窗口",
            &pomo_label,
            roast_label,
        ];
        for (i, lbl) in tile_labels.iter().enumerate() {
            let r = action_rect(i);
            let hot = hover == Part::Action(i);
            let active_pomo = i == 6 && pomo_left.is_some();
            SelectObject(mem_dc, HGDIOBJ(if hot || active_pomo { bold.0 } else { font.0 }));
            let fg = if hot {
                0xc4720a
            } else if active_pomo {
                0xd63b36
            } else {
                TEXT_RGB
            };
            draw_txt(mem_dc, [r[0], r[1] + 29.0, r[2], 19.0], s, lbl, fg, DT_CENTER);
        }

        // 第二区：衣橱试穿
        SelectObject(mem_dc, HGDIOBJ(small_bold.0));
        draw_txt(mem_dc, [PAD_X, 177.0, 260.0, 16.0], s, "衣橱试穿（连点直接换装，不关面板）", SUB_RGB, DT_LEFT);
        if !cfg.outfit.is_empty() {
            let clr = clear_outfit_rect();
            SelectObject(mem_dc, HGDIOBJ(small.0));
            draw_txt(mem_dc, clr, s, "摘配饰", SUB_RGB, DT_CENTER);
        }

        let cur_costume = costume::normalize(&cfg.costume);
        for (i, (key, lbl, _)) in WARDROBE.iter().enumerate() {
            let r = wardrobe_rect(i);
            let active = if let Some(acc) = key.strip_prefix("outfit:") {
                cfg.outfit.iter().any(|x| x == acc)
            } else {
                !custom_skin && cur_costume == *key
            };
            SelectObject(mem_dc, HGDIOBJ(if active { small_bold.0 } else { small.0 }));
            draw_txt(
                mem_dc,
                [r[0] + 15.0, r[1], r[2] - 17.0, r[3]],
                s,
                lbl,
                if active { 0xffffff } else { TEXT_RGB },
                DT_CENTER,
            );
        }

        // 第三区：独立音量
        SelectObject(mem_dc, HGDIOBJ(small_bold.0));
        draw_txt(mem_dc, [PAD_X, 260.0, 120.0, 18.0], s, "独立音量", SUB_RGB, DT_LEFT);

        let muted = cfg.tts.muted;
        let mr = mute_rect();
        SelectObject(mem_dc, HGDIOBJ(if muted { small_bold.0 } else { small.0 }));
        draw_txt(
            mem_dc,
            mr,
            s,
            if muted { "恢复出声" } else { "一键静音" },
            if muted { 0xffffff } else { TEXT_RGB },
            DT_CENTER,
        );

        SelectObject(mem_dc, HGDIOBJ(font.0));
        let v_fg = if muted { SUB_RGB } else { TEXT_RGB };
        draw_txt(mem_dc, [35.0, ROW_VOICE_Y - 10.0, 38.0, 20.0], s, "语音", v_fg, DT_LEFT);
        draw_txt(mem_dc, [35.0, ROW_MUSIC_Y - 10.0, 38.0, 20.0], s, "音乐", v_fg, DT_LEFT);

        SelectObject(mem_dc, HGDIOBJ(bold.0));
        let vp = format!("{}%", cfg.tts.voice_pct());
        let mp = format!("{}%", cfg.tts.music_pct());
        draw_txt(mem_dc, [292.0, ROW_VOICE_Y - 10.0, 42.0, 20.0], s, &vp, v_fg, DT_RIGHT);
        draw_txt(mem_dc, [292.0, ROW_MUSIC_Y - 10.0, 42.0, 20.0], s, &mp, v_fg, DT_RIGHT);

        // 第四区：底部工具胶囊
        SelectObject(mem_dc, HGDIOBJ(small.0));
        let memo_lbl = if pending_memos > 0 {
            format!("备忘({})", pending_memos.min(99))
        } else {
            "备忘".into()
        };
        let foot_labels = [memo_lbl.as_str(), "签到", "天气", "状态", "设置", "隐藏", "更多▾"];
        for (i, fl) in foot_labels.iter().enumerate() {
            let fr = footer_rect(i);
            let fhot = hover == Part::Footer(i);
            SelectObject(mem_dc, HGDIOBJ(if fhot { small_bold.0 } else { small.0 }));
            draw_txt(mem_dc, fr, s, fl, if fhot { TEXT_RGB } else { 0x6a5240 }, DT_CENTER);
        }

        SelectObject(mem_dc, old_f);
        let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(HGDIOBJ(mem_bmp.0));
        let _ = DeleteDC(mem_dc);
        let _ = EndPaint(hwnd, &ps);
    }
}
