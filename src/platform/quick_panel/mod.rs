//! 奶油风「哈基米快捷面板」（`HakimiQuickPanel`，方案 1）：
//! 右键点击桌宠时在她身旁弹出的圆角快捷卡片，彻底告别多级系统子菜单走钢丝：
//! - 顶部：猫爪标题 + `🎭 角色切换` 下拉胶囊 + `×` 关闭钮
//! - 第一区（2×4 网格，零折叠一键直达）：聊聊天、扔鱼干、喂蜂蜜、逗猫棒、跳支舞、爬窗口、番茄钟、看屏吐槽
//!   （对跳舞/爬窗/番茄钟右键还可展开细分选项）
//! - 第二区（2×5 衣橱胶囊，连点试穿不关面板）：8 套衣服 + 圆眼镜/圣诞帽开关 + 一键摘配饰
//! - 第三区（内嵌双声道音量）：语音滑块 + 音乐滑块 + 一键静音（支持拖拽与滚轮单调，120Hz 实时生效）
//! - 第四区（底部工具条）：备忘(带待办数)、签到、天气、状态、设置、隐藏、更多▾（呼出传统完整菜单兜底）
use super::panel_icons::{PanelIcon, blit_pixmap_to_dc, draw_icon, fill_circle, fill_rrect, hline, rgba};
use super::settings::ui_faces;
use super::sys::wide;
use super::volume::{pick_popup_pos, step_pct};
use crate::core::{config, costume, memo, skin};
use crate::platform::win;
use crate::types::{AppEvent, MenuAction};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use tiny_skia::{Pixmap, Transform};
use tray_icon::menu::{ContextMenu, Menu, MenuItem, PredefinedMenuItem};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

mod events;
mod paint;
use events::wnd_proc;
#[cfg(test)]
use paint::render_shapes_pixmap;

const CLASS: PCWSTR = w!("HakimiQuickPanel");
pub const PANEL_W: f32 = 348.0;
pub const PANEL_H: f32 = 364.0;
const PAD_X: f32 = 14.0;
const INNER_W: f32 = PANEL_W - PAD_X * 2.0; // 320.0

const SLIDER_X0: f32 = 76.0;
const SLIDER_X1: f32 = 288.0;
const ROW_VOICE_Y: f32 = 291.0;
const ROW_MUSIC_Y: f32 = 313.0;

const WM_MOUSELEAVE_U32: u32 = 0x02A3;
const WM_DPICHANGED_U32: u32 = 0x02E0;
const WA_INACTIVE_U16: usize = 0;

const fn cref(rgb: u32) -> COLORREF {
    COLORREF(((rgb >> 16) & 0xff) | (rgb & 0x00ff00) | ((rgb & 0xff) << 16))
}

const BG_RGB: u32 = 0xfffbf4;
const BORDER_RGB: u32 = 0xe5cfaf;
const DIVIDER_RGB: u32 = 0xeee0cc;
const TEXT_RGB: u32 = 0x3a2416;
const SUB_RGB: u32 = 0x9a8573;
const TILE_BG: u32 = 0xffffff;
const TILE_BORDER: u32 = 0xead9c3;
const TILE_HOT_BG: u32 = 0xffefd2;
const TILE_HOT_BORDER: u32 = 0xf5a623;
const CHIP_BG: u32 = 0xfff4e5;
const CHIP_HOT_BG: u32 = 0xffe8c7;
const CHIP_BORDER: u32 = 0xe8d4ba;
const ACCENT_RGB: u32 = 0xf5a623;
const ACCENT_HOT_RGB: u32 = 0xe09212;
const TRACK_BG_RGB: u32 = 0xefe3d3;
const MUTED_RGB: u32 = 0xc8b8a6;
const FOOT_BG: u32 = 0xf9f0e2;
const FOOT_HOT_BG: u32 = 0xf3e2c7;
const CLOSE_HOT_BG: u32 = 0xfdecea;
const CLOSE_HOT_FG: u32 = 0xe04b3e;
const CLOSE_IDLE_FG: u32 = 0xa88e7c;

static PANEL_HWND: AtomicIsize = AtomicIsize::new(0);
static PANEL_VISIBLE: AtomicBool = AtomicBool::new(false);

const WARDROBE: [(&str, &str, u32); 9] = [
    ("sailor", "水手服", 0x62aef7),
    ("hoodie", "卫衣", 0xd8c2aa),
    ("pajama", "睡衣", 0xa78bfa),
    ("maid", "女仆装", 0x6b4630),
    ("jk", "JK服", 0x3b82f6),
    ("idol", "偶像服", 0xf472b6),
    ("swim", "泳装", 0x38bdf8),
    ("xmas", "圣诞裙", 0xef5350),
    ("outfit:glasses", "圆眼镜", 0xf5a623),
];

const FOOTER_WIDTHS: [f32; 7] = [48.0, 41.0, 41.0, 41.0, 41.0, 41.0, 43.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    None,
    RoleBtn,
    CloseBtn,
    Action(usize),
    ClearOutfit,
    Wardrobe(usize),
    MuteBtn,
    VoiceSlider,
    MusicSlider,
    Footer(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragSlider {
    None,
    Voice,
    Music,
}

struct PanelState {
    hwnd: HWND,
    scale: f32,
    font: HFONT,
    bold: HFONT,
    title_bold: HFONT,
    small: HFONT,
    small_bold: HFONT,
    hover: Part,
    drag: DragSlider,
    tracking_leave: bool,
    dirty_disk: bool,
}

thread_local! {
    static PANEL: RefCell<Option<PanelState>> = const { RefCell::new(None) };
    /// 弹出附属原生子菜单期间置 true，忽略 WA_INACTIVE
    static SUBMENU_OPEN: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn hwnd() -> Option<HWND> {
    let h = PANEL_HWND.load(Ordering::Relaxed);
    (h != 0).then_some(HWND(h as *mut _))
}

pub fn is_visible() -> bool {
    PANEL_VISIBLE.load(Ordering::Relaxed)
}

pub fn slider_pos_to_pct(lx: f32) -> u8 {
    let span = (SLIDER_X1 - SLIDER_X0).max(1.0);
    (((lx - SLIDER_X0) / span).clamp(0.0, 1.0) * 100.0).round() as u8
}

fn role_rect() -> [f32; 4] {
    [184.0, 11.0, 118.0, 24.0]
}

fn close_rect() -> [f32; 4] {
    [308.0, 11.0, 26.0, 24.0]
}

fn action_rect(idx: usize) -> [f32; 4] {
    let (col, row) = (idx % 4, idx / 4);
    let (cw, ch, gx, gy) = (75.5, 50.0, 6.0, 6.0);
    [PAD_X + col as f32 * (cw + gx), 66.0 + row as f32 * (ch + gy), cw, ch]
}

fn clear_outfit_rect() -> [f32; 4] {
    [282.0, 176.0, 52.0, 18.0]
}

fn wardrobe_rect(idx: usize) -> [f32; 4] {
    let (ph, gx, gy) = (23.0, 5.0, 5.0);
    if idx < 5 {
        let pw = 60.0;
        [PAD_X + idx as f32 * (pw + gx), 197.0, pw, ph]
    } else {
        let col = idx - 5;
        let pw = 76.25;
        [PAD_X + col as f32 * (pw + gx), 197.0 + ph + gy, pw, ph]
    }
}

fn mute_rect() -> [f32; 4] {
    [268.0, 258.0, 66.0, 21.0]
}

fn footer_rect(idx: usize) -> [f32; 4] {
    let mut x = PAD_X;
    for w in FOOTER_WIDTHS.iter().take(idx) {
        x += *w + 4.0;
    }
    [x, 335.0, FOOTER_WIDTHS[idx], 22.0]
}

fn in_rect(lx: f32, ly: f32, r: [f32; 4]) -> bool {
    lx >= r[0] && lx <= r[0] + r[2] && ly >= r[1] && ly <= r[1] + r[3]
}

fn in_slider(lx: f32, ly: f32, cy: f32) -> bool {
    (SLIDER_X0 - 9.0..=SLIDER_X1 + 9.0).contains(&lx) && (cy - 10.5..=cy + 10.5).contains(&ly)
}

/// 纯逻辑命中检测（可单测）
pub fn part_at(lx: f32, ly: f32, has_outfit: bool) -> Part {
    if in_rect(lx, ly, close_rect()) {
        return Part::CloseBtn;
    }
    if in_rect(lx, ly, role_rect()) {
        return Part::RoleBtn;
    }
    for i in 0..8 {
        if in_rect(lx, ly, action_rect(i)) {
            return Part::Action(i);
        }
    }
    if has_outfit && in_rect(lx, ly, clear_outfit_rect()) {
        return Part::ClearOutfit;
    }
    for i in 0..WARDROBE.len() {
        if in_rect(lx, ly, wardrobe_rect(i)) {
            return Part::Wardrobe(i);
        }
    }
    if in_rect(lx, ly, mute_rect()) {
        return Part::MuteBtn;
    }
    if in_slider(lx, ly, ROW_VOICE_Y) {
        return Part::VoiceSlider;
    }
    if in_slider(lx, ly, ROW_MUSIC_Y) {
        return Part::MusicSlider;
    }
    for i in 0..7 {
        if in_rect(lx, ly, footer_rect(i)) {
            return Part::Footer(i);
        }
    }
    Part::None
}

unsafe fn create_fonts(s: f32) -> (HFONT, HFONT, HFONT, HFONT, HFONT) {
    let (body_face, bold_face) = ui_faces();
    let mk = |size: f32, bold: bool| {
        let fw = wide(if bold { bold_face } else { body_face });
        // SAFETY: `fw` 为有效 NUL 结尾 UTF-16 字体名并在 `CreateFontW` 调用期间存活；返回的 `HFONT` 由 `delete_fonts` 释放。
        unsafe {
            CreateFontW(
                -(size * s).round() as i32,
                0,
                0,
                0,
                if bold { FW_BOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                FF_DONTCARE.0 as u32,
                PCWSTR(fw.as_ptr()),
            )
        }
    };
    (mk(12.2, false), mk(12.2, true), mk(14.5, true), mk(11.3, false), mk(11.3, true))
}

unsafe fn delete_fonts(fs: (HFONT, HFONT, HFONT, HFONT, HFONT)) {
    for f in [fs.0, fs.1, fs.2, fs.3, fs.4] {
        if !f.is_invalid() {
            // SAFETY: 调用方保证传入字体句柄未再被任何设备上下文选中且仅释放一次。
            unsafe {
                let _ = DeleteObject(HGDIOBJ(f.0));
            }
        }
    }
}

unsafe fn apply_round_rgn(hwnd: HWND, w: i32, h: i32, s: f32) {
    let rad = (16.0 * s).round() as i32;
    // SAFETY: `hwnd` 为有效面板窗口；成功调用 `SetWindowRgn` 后区域句柄所有权移交给系统。
    unsafe {
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, rad, rad);
        if !rgn.is_invalid() {
            let _ = SetWindowRgn(hwnd, Some(rgn), true);
        }
    }
}

fn ensure_created() -> Option<HWND> {
    if let Some(h) = PANEL.with(|c| c.borrow().as_ref().map(|p| p.hwnd))
        && win::is_window(h)
    {
        return Some(h);
    }
    let owner = super::main_hwnd().unwrap_or_default();
    let s = win::dpi_scale(owner);
    let hinst = win::module_handle();
    if hinst.0.is_null() {
        return None;
    }
    // SAFETY: 仅在 UI 线程注册快捷面板窗口类并创建弹窗；`WNDCLASSEXW.cbSize` 正确，创建的窗口与字体句柄由 `shutdown` 释放。
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let w = (PANEL_W * s).round() as i32;
        let h = (PANEL_H * s).round() as i32;
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            CLASS,
            w!("哈基米快捷面板"),
            WS_POPUP,
            0,
            0,
            w,
            h,
            if owner.is_invalid() { None } else { Some(owner) },
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        apply_round_rgn(hwnd, w, h, s);
        let (font, bold, title_bold, small, small_bold) = create_fonts(s);
        PANEL_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        PANEL.with(|c| {
            *c.borrow_mut() = Some(PanelState {
                hwnd,
                scale: s,
                font,
                bold,
                title_bold,
                small,
                small_bold,
                hover: Part::None,
                drag: DragSlider::None,
                tracking_leave: false,
                dirty_disk: false,
            });
        });
        Some(hwnd)
    }
}

fn place_near_pet(hwnd: HWND) {
    let Some(pet) = super::main_hwnd() else { return };
    let mut pr = RECT::default();
    // SAFETY: `pet` 为主窗口句柄，`pr` 为栈上可写 `RECT`。
    let rect_res = unsafe { GetWindowRect(pet, &mut pr) };
    if rect_res.is_err() {
        return;
    }
    let s = win::dpi_scale(pet);
    PANEL.with(|c| {
        if let Some(p) = c.borrow_mut().as_mut()
            && (p.scale - s).abs() > 0.01
        {
            let old = (p.font, p.bold, p.title_bold, p.small, p.small_bold);
            p.scale = s;
            // SAFETY: 在 UI 线程按新的 DPI 缩放系数重建面板字体。
            let nf = unsafe { create_fonts(s) };
            p.font = nf.0;
            p.bold = nf.1;
            p.title_bold = nf.2;
            p.small = nf.3;
            p.small_bold = nf.4;
            // SAFETY: `old` 已被新字体替换且当前不在 `WM_PAINT` 中被任何 DC 选中。
            unsafe { delete_fonts(old) };
        }
    });
    let w = (PANEL_W * s).round() as i32;
    let h = (PANEL_H * s).round() as i32;
    let wa = super::work_area_of(pet);
    let gap = (8.0 * s).round() as i32;
    let (x, y) = pick_popup_pos(pr, (w, h), wa, gap);
    // SAFETY: `hwnd` 为有效的快捷面板窗口，按新尺寸刷新圆角窗口区域。
    unsafe {
        apply_round_rgn(hwnd, w, h, s);
    }
    win::set_window_pos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
}

/// 右键桌宠：已开则收起，未开则收起迷你音量条并弹出快捷面板
pub fn toggle() {
    if is_visible() {
        hide();
    } else {
        open();
    }
}

pub fn open() {
    super::volume::hide();
    let Some(hwnd) = ensure_created() else { return };
    place_near_pet(hwnd);
    PANEL_VISIBLE.store(true, Ordering::Relaxed);
    win::show_window(hwnd, SW_SHOW);
    // SAFETY: `hwnd` 为已创建的快捷面板窗口，`SetForegroundWindow` 仅切换前台激活状态。
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
    win::set_focus(hwnd);
    win::invalidate(hwnd, false);
}

pub fn sync_if_open() {
    if !is_visible() {
        return;
    }
    if let Some(h) = hwnd() {
        win::invalidate(h, false);
    }
}

pub fn follow_pet() {
    if !is_visible() {
        return;
    }
    let dragging = PANEL.with(|c| c.borrow().as_ref().is_some_and(|p| p.drag != DragSlider::None));
    if dragging {
        return;
    }
    if let Some(h) = hwnd() {
        place_near_pet(h);
    }
}

pub fn hide() {
    flush_if_dirty();
    PANEL_VISIBLE.store(false, Ordering::Relaxed);
    PANEL.with(|c| {
        if let Some(p) = c.borrow_mut().as_mut() {
            p.drag = DragSlider::None;
            p.hover = Part::None;
        }
    });
    if let Some(h) = hwnd() {
        win::show_window(h, SW_HIDE);
    }
}

pub fn shutdown() {
    flush_if_dirty();
    PANEL_VISIBLE.store(false, Ordering::Relaxed);
    let old = PANEL.with(|c| c.borrow_mut().take());
    PANEL_HWND.store(0, Ordering::Relaxed);
    if let Some(p) = old {
        if win::is_window(p.hwnd) {
            win::destroy_window(p.hwnd);
        }
        // SAFETY: 面板窗口已销毁且不会再重绘，安全释放全部关联字体句柄。
        unsafe {
            delete_fonts((p.font, p.bold, p.title_bold, p.small, p.small_bold));
        }
    }
}

fn flush_if_dirty() {
    let dirty = PANEL.with(|c| {
        c.borrow_mut()
            .as_mut()
            .map(|p| std::mem::replace(&mut p.dirty_disk, false))
            .unwrap_or(false)
    });
    if dirty {
        config::flush();
        super::menu::refresh();
        super::settings::sync_external_volume();
    }
}

fn repaint_self() {
    if let Some(h) = hwnd() {
        win::invalidate(h, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_covers_all_panel_zones_without_overlap() {
        // 顶部按钮
        assert_eq!(part_at(240.0, 22.0, false), Part::RoleBtn);
        assert_eq!(part_at(320.0, 22.0, false), Part::CloseBtn);

        // 8 个互动格子都能准确命中
        for i in 0..8 {
            let r = action_rect(i);
            assert_eq!(part_at(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, false), Part::Action(i));
        }

        // 摘配饰仅在有配饰时可点
        let clr = clear_outfit_rect();
        assert_eq!(part_at(clr[0] + 10.0, clr[1] + 8.0, false), Part::None);
        assert_eq!(part_at(clr[0] + 10.0, clr[1] + 8.0, true), Part::ClearOutfit);

        // 9 个衣橱胶囊都可命中，两行总宽均严格对齐 320px
        let last_r0 = wardrobe_rect(4);
        let last_r1 = wardrobe_rect(8);
        assert!((last_r0[0] + last_r0[2] - (PANEL_W - PAD_X)).abs() < 0.01);
        assert!((last_r1[0] + last_r1[2] - (PANEL_W - PAD_X)).abs() < 0.01);
        for i in 0..WARDROBE.len() {
            let r = wardrobe_rect(i);
            assert_eq!(part_at(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, true), Part::Wardrobe(i));
        }

        // 音量滑块与静音钮
        let mr = mute_rect();
        assert_eq!(part_at(mr[0] + 20.0, mr[1] + 10.0, false), Part::MuteBtn);
        assert_eq!(part_at((SLIDER_X0 + SLIDER_X1) * 0.5, ROW_VOICE_Y, false), Part::VoiceSlider);
        assert_eq!(part_at((SLIDER_X0 + SLIDER_X1) * 0.5, ROW_MUSIC_Y, false), Part::MusicSlider);
        assert_eq!(slider_pos_to_pct(SLIDER_X0), 0);
        assert_eq!(slider_pos_to_pct((SLIDER_X0 + SLIDER_X1) * 0.5), 50);
        assert_eq!(slider_pos_to_pct(SLIDER_X1), 100);

        // 底部 7 个工具胶囊总宽严格对齐 320px
        let last_foot = footer_rect(6);
        assert!((last_foot[0] + last_foot[2] - (PANEL_W - PAD_X)).abs() < 0.01);
        for i in 0..7 {
            let r = footer_rect(i);
            assert_eq!(part_at(r[0] + r[2] * 0.5, r[1] + r[3] * 0.5, false), Part::Footer(i));
        }
    }

    #[test]
    fn shapes_and_icons_render_headlessly_at_100_and_150_dpi() {
        let mut cfg = config::Config {
            costume: "maid".into(),
            outfit: vec!["glasses".into()],
            ..Default::default()
        };
        let pm1 = render_shapes_pixmap((348, 364), 1.0, Part::Action(4), DragSlider::None, &cfg, false, false).expect("100% dpi");
        assert_eq!((pm1.width(), pm1.height()), (348, 364));

        cfg.tts.muted = true;
        let pm2 = render_shapes_pixmap((522, 546), 1.5, Part::Wardrobe(3), DragSlider::Voice, &cfg, false, true).expect("150% dpi");
        assert_eq!((pm2.width(), pm2.height()), (522, 546));
    }
}
