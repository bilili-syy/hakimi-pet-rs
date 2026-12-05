//! 设置窗口：原生 Win32 控件（不用 webview / GUI 库）。点「⚙️ 设置…」时才创建，关掉就整个销毁，不常驻。
//!
//! - 左边分类列表（AI 聊天 / 语音 / 常规 / 备忘录 / 周报），右边是对应的一页控件；底部「恢复默认」「保存」「取消」。
//! - 「备忘录」页例外：增删改直接写 memo.json（core::memo），不等底部「保存」。
//! - 只在保存时写 config.json：拿 `config::get()` 的副本改已知字段（未知字段原样留着），原子写回，
//!   然后走和菜单「重新加载设置」同一条路（`settings:reload`）让改动马上生效。
//! - 「测试连接」「试听」在后台线程跑，结果 PostMessage 回窗口。Key 不进日志。
//! - comctl32 v6 外观：程序没有清单，临时用一个激活上下文（ActCtx）创建控件。
//! - 纯逻辑（服务商预设、识别、校验）放在文件末尾，有单元测试。
use super::sys::wide;
use crate::core::config::{self, Config};
use crate::core::memo::{Dt, Repeat};
use crate::platform::win;
use std::cell::{Cell, RefCell};
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use windows::Win32::Foundation::{COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DeleteObject, FF_DONTCARE,
    FW_BOLD, FW_NORMAL, GetMonitorInfoW, HBRUSH, HDC, HFONT, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, OUT_DEFAULT_PRECIS, SetBkColor, SetTextColor,
};
use windows::Win32::System::ApplicationInstallationAndServicing::{ACTCTXW, ActivateActCtx, CreateActCtxW, DeactivateActCtx};
use windows::Win32::UI::Controls::{ICC_BAR_CLASSES, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, CreateWindowExW, DefWindowProcW, DestroyIcon, HICON, HMENU, IDC_ARROW, IDC_HAND, IDNO, IDYES,
    IsDialogMessageW, LoadCursorW, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_YESNO, MB_YESNOCANCEL, MSG,
    RegisterClassExW, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetCursor,
    SetForegroundWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_NCDESTROY, WM_SETFONT,
    WM_SETICON, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

mod ai_page;
mod controls;
mod general_page;
mod logic;
mod memo_page;
mod paint;
mod report_page;
mod voice_page;
mod wndproc;
use ai_page::*;
pub use controls::MIMO_KEY_URL;
use controls::*;
use general_page::*;
pub use logic::*;
use memo_page::*;
pub(crate) use paint::{aa_round, style_caption, ui_faces};
use paint::*;
pub use voice_page::sync_external_volume;
use voice_page::*;
use wndproc::wndproc;

/// 一个控件：逻辑坐标（DPI 变了重排用）+ 属于哪一页（0 = 每页都显示）
struct Ctl {
    h: HWND,
    r: [f32; 4],
    page: u8,
}

struct Dlg {
    hwnd: HWND,
    scale: f32,
    font: HFONT,
    bold: HFONT,
    link: HFONT,
    /// 导航栏（未选中 / 选中）
    nav: HFONT,
    nav_bold: HFONT,
    icon: Option<HICON>,
    ctls: Vec<Ctl>,
    /// 自绘的输入框圆角外框：(逻辑矩形, 里面那个 Edit, 页)
    frames: Vec<([f32; 4], HWND, u8)>,
    page: u8,
    /// 打开时的配置（取消/判断有没有改动用）
    orig: Config,
    orig_autostart: bool,
    /// 当前服务商预设（PRESETS 下标）
    preset: usize,
    /// 后台任务代号：窗口关掉/再点一次后旧结果作废
    test_gen: u64,
    play_gen: u64,
    update_gen: u64,
    /// 备忘录页：列表第 i 行是哪条、选中的那条、上次刷新时的数据版本
    memo_ids: Vec<u64>,
    memo_sel: Option<u64>,
    memo_ver: u64,
    /// 周报页：勾选框第 i 个对应的记忆 + 右侧实时缩略图 (BGRA, w, h)
    report_mems: Vec<String>,
    report_preview: Option<(Vec<u8>, i32, i32)>,
}

thread_local! {
    static DLG: RefCell<Option<Dlg>> = const { RefCell::new(None) };
    /// 白底画刷（WM_CTLCOLOR* 用；窗口销毁时删）
    static BRUSH: Cell<isize> = const { Cell::new(0) };
    /// 导航栏 / 输入框底色画刷
    static SIDE_BRUSH: Cell<isize> = const { Cell::new(0) };
    static FIELD_BRUSH: Cell<isize> = const { Cell::new(0) };
    /// 「测试连接」「试听」结果颜色：0 灰 / 1 绿 / -1 红
    static RESULT_COLOR: Cell<[i8; 2]> = const { Cell::new([0, 0]) };
    /// 备忘录页提示文字是否为报错（⚠️ 开头标红，其余标绿）
    pub(super) static MEMO_MSG_ERR: Cell<bool> = const { Cell::new(false) };
    /// 编码助手接入状态文字颜色：0 灰 / 1 绿 / -1 红
    pub(super) static CODING_STATUS_COLOR: Cell<i8> = const { Cell::new(0) };
}
static HWND_ATOMIC: AtomicIsize = AtomicIsize::new(0);
static GEN: AtomicU64 = AtomicU64::new(1);
/// (控件 id, 代号, 成功?, 文字)
static RESULTS: Mutex<Vec<(i32, u64, bool, String)>> = Mutex::new(Vec::new());
/// 测试连接时从本机模型服务读到的模型表：(代号, 模型名们, 选中的)
static FOUND_MODELS: Mutex<Option<(u64, Vec<String>, String)>> = Mutex::new(None);
static ACTCTX: AtomicIsize = AtomicIsize::new(0);

fn hinst() -> HINSTANCE {
    win::module_handle()
}

/// 设置窗口开着吗
pub fn is_open() -> bool {
    HWND_ATOMIC.load(Ordering::Relaxed) != 0
}

pub(crate) fn hwnd() -> Option<HWND> {
    let h = HWND_ATOMIC.load(Ordering::Relaxed);
    (h != 0).then_some(HWND(h as *mut _))
}

/// 主消息循环里先给设置窗口一次机会（Tab 切换焦点、回车=保存/激活聚焦按钮、Esc=取消、备忘列表按 Del 删除）
pub fn dialog_message(msg: &MSG) -> bool {
    let h = HWND_ATOMIC.load(Ordering::Relaxed);
    if h == 0 {
        return false;
    }
    let hwnd = HWND(h as *mut _);
    if !win::is_window(hwnd) {
        return false;
    }
    if msg.hwnd != hwnd {
        // SAFETY: `hwnd` 已通过 `is_window` 校验，`IsChild` 仅查询窗口父子关系。
        let is_child = unsafe { windows::Win32::UI::WindowsAndMessaging::IsChild(hwnd, msg.hwnd).as_bool() };
        if !is_child {
            return false;
        }
    }
    if msg.message == 0x0100 /* WM_KEYDOWN */ {
        // 备忘录列表聚焦时按 Delete 键直接触发删除
        if msg.wParam.0 == 0x2E /* VK_DELETE */ {
            let on_memo_list = with(|d| {
                // SAFETY: `GetFocus` 无参数，返回当前线程拥有键盘焦点的窗口句柄。
                let f = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() };
                d.page == 4 && d.c(ID_MEMO_LIST) == f && d.memo_sel.is_some()
            })
            .unwrap_or(false);
            if on_memo_list {
                memo_del_selected(hwnd);
                return true;
            }
        }
        // 回车键：备忘录输入框里直接添加/保存；聚焦在自绘按钮（BS_OWNERDRAW）上时激活该按钮
        if msg.wParam.0 == 0x0D /* VK_RETURN */ {
            // SAFETY: `GetFocus` 无参数，返回当前线程拥有键盘焦点的窗口句柄。
            let focus = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() };
            let in_memo_edit = with(|d| {
                d.page == 4 && [ID_MEMO_TEXT, ID_MEMO_DATE, ID_MEMO_TIME].iter().any(|i| d.c(*i) == focus)
            })
            .unwrap_or(false);
            if in_memo_edit {
                memo_save_ui(hwnd);
                return true;
            }
            // SAFETY: 仅在 `focus` 非无效句柄时查询其启用状态、类名、样式与控件 ID，并在 UI 线程向有效 `hwnd` 发送 `WM_COMMAND`。
            unsafe {
                if !focus.is_invalid() && windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(focus).as_bool() {
                    let mut cls = [0u16; 16];
                    let n = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(focus, &mut cls).max(0) as usize;
                    let style = windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(
                        focus,
                        windows::Win32::UI::WindowsAndMessaging::GWL_STYLE,
                    ) as u32;
                    if String::from_utf16_lossy(&cls[..n]).eq_ignore_ascii_case("Button") && (style & 0x0F) == BS_OWNERDRAW {
                        let id = windows::Win32::UI::WindowsAndMessaging::GetDlgCtrlID(focus);
                        if id > 0 {
                            SendMessageW(hwnd, WM_COMMAND, Some(WPARAM(id as usize)), Some(LPARAM(focus.0 as isize)));
                            return true;
                        }
                    }
                }
            }
        }
    }
    // SAFETY: `hwnd` 已通过 `is_window` 校验，`msg` 为当前消息循环的有效只读引用。
    unsafe { IsDialogMessageW(hwnd, msg).as_bool() }
}

/// 打开设置窗口并（若在 AI 页且未填 Key）直接把光标放进 API Key 框
pub fn open_focus_key(page: u8) {
    open(page);
    if page == 0 {
        with(|d| {
            if !preset_is_local(d.preset) && get_text(d.c(ID_KEY)).trim().is_empty() {
                win::set_focus(d.c(ID_KEY));
            }
        });
    }
}

/// 打开设置窗口（已经开着就恢复并切到对应页提到前台）。page：0 AI / 1 语音 / 2 常规 / 3 备忘录 / 4 周报
pub fn open(page: u8) {
    let max_page = (PAGES.len() - 1) as u8;
    let h = HWND_ATOMIC.load(Ordering::Relaxed);
    if h != 0 {
        let hwnd = HWND(h as *mut _);
        if win::is_window(hwnd) {
            win::show_window(hwnd, SW_RESTORE);
            // SAFETY: `hwnd` 已通过 `is_window` 校验，`SetForegroundWindow` 仅切换前台激活状态。
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            with(|d| d.show_page(page.min(max_page)));
            return;
        }
        HWND_ATOMIC.store(0, Ordering::Relaxed);
    }
    if let Err(e) = create(page) {
        crate::core::log::log(&format!("settings window failed: {e}"));
    }
}

/// 主程序退出时关闭已打开的设置窗口
pub fn close_now() {
    let h = HWND_ATOMIC.load(Ordering::Acquire);
    if h != 0 {
        let hwnd = HWND(h as *mut _);
        if win::is_window(hwnd) {
            win::destroy_window(hwnd);
        }
    }
}

/// comctl32 v6 的激活上下文（没清单的程序拿到新外观的标准做法）。失败就用老外观，不影响功能
fn actctx() -> Option<HANDLE> {
    let h = ACTCTX.load(Ordering::Relaxed);
    if h != 0 {
        return Some(HANDLE(h as *mut _));
    }
    const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
</assembly>"#;
    let path = std::env::temp_dir().join("hakimi-pet-comctl6.manifest");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(MANIFEST) {
        std::fs::write(&path, MANIFEST).ok()?;
    }
    let p = wide(&path.to_string_lossy());
    let ctx = ACTCTXW { cbSize: std::mem::size_of::<ACTCTXW>() as u32, lpSource: PCWSTR(p.as_ptr()), ..Default::default() };
    // SAFETY: `ctx.cbSize` 与 `ACTCTXW` 字节大小一致，`p` 为有效 NUL 结尾 UTF-16 路径并在调用期间存活。
    let h = unsafe { CreateActCtxW(&ctx) }.ok()?;
    ACTCTX.store(h.0 as isize, Ordering::Relaxed);
    Some(h)
}

fn create(page: u8) -> windows::core::Result<()> {
    let ctx = actctx();
    let mut cookie = 0usize;
    let activated = ctx.is_some_and(|c| {
        // SAFETY: `c` 为 `CreateActCtxW` 返回的有效激活上下文句柄，`cookie` 为栈上可写变量。
        unsafe { ActivateActCtx(Some(c), &mut cookie).is_ok() }
    });
    let r = create_inner(page);
    if activated {
        // SAFETY: `activated` 为 true，确保 `cookie` 来自上方配对成功的 `ActivateActCtx` 调用。
        unsafe {
            let _ = DeactivateActCtx(0, cookie);
        }
    }
    r
}

fn create_inner(page: u8) -> windows::core::Result<()> {
    // SAFETY: 仅在 UI 线程创建设置窗口；所有 Win32 结构体均设置正确的尺寸字段，画刷/字体/图标句柄在 `WM_NCDESTROY` 中统一释放。
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            // 背景在 WM_ERASEBKGND 里自己画（导航栏、输入框圆角框、分隔线）
            hbrBackground: HBRUSH::default(),
            ..Default::default()
        };
        RegisterClassExW(&wc); // 第二次打开时已注册，失败无所谓

        // 用宠物所在显示器的 DPI，窗口放在那块屏幕中间
        let pet = super::main_hwnd();
        let dpi = pet.map(|h| GetDpiForWindow(h)).filter(|d| *d > 0).unwrap_or(96);
        let scale = dpi as f32 / 96.0;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let mut rc = RECT { left: 0, top: 0, right: (W * scale).round() as i32, bottom: (H * scale).round() as i32 };
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), dpi);
        let (ww, wh) = (rc.right - rc.left, rc.bottom - rc.top);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mon = MonitorFromWindow(pet.unwrap_or_default(), MONITOR_DEFAULTTONEAREST);
        let wa = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        };
        let x = wa.left + ((wa.right - wa.left) - ww).max(0) / 2;
        let y = wa.top + ((wa.bottom - wa.top) - wh).max(0) / 2;

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("哈基米设置"),
            style,
            x,
            y,
            ww,
            wh,
            None,
            None,
            Some(hinst()),
            None,
        )?;
        HWND_ATOMIC.store(hwnd.0 as isize, Ordering::Relaxed);
        BRUSH.with(|b| b.set(CreateSolidBrush(BG).0 as isize));
        SIDE_BRUSH.with(|b| b.set(CreateSolidBrush(SIDE).0 as isize));
        FIELD_BRUSH.with(|b| b.set(CreateSolidBrush(FIELD).0 as isize));
        style_caption(hwnd);
        RESULT_COLOR.with(|c| c.set([0, 0]));

        let cfg = config::get();
        let mut d = Dlg {
            hwnd,
            scale,
            font: HFONT::default(),
            bold: HFONT::default(),
            link: HFONT::default(),
            nav: HFONT::default(),
            nav_bold: HFONT::default(),
            icon: make_icon(),
            ctls: Vec::new(),
            frames: Vec::new(),
            page: 0,
            orig: (*cfg).clone(),
            orig_autostart: super::sys::is_autostart(),
            preset: 0,
            test_gen: 0,
            play_gen: 0,
            update_gen: 0,
            memo_ids: Vec::new(),
            memo_sel: None,
            memo_ver: 0,
            report_mems: Vec::new(),
            report_preview: None,
        };
        let _ = d.make_fonts();
        if let Some(i) = d.icon {
            SendMessageW(hwnd, WM_SETICON, Some(WPARAM(0)), Some(LPARAM(i.0 as isize)));
            SendMessageW(hwnd, WM_SETICON, Some(WPARAM(1)), Some(LPARAM(i.0 as isize)));
        }
        d.build();
        d.fill(&cfg, d.orig_autostart);
        d.show_page(page.min((PAGES.len() - 1) as u8));
        DLG.with(|c| *c.borrow_mut() = Some(d));
        win::show_window(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        Ok(())
    }
}

/// tray.png → 窗口图标（解码完就丢，只留 HICON）
pub(crate) fn make_icon() -> Option<HICON> {
    let png = crate::assets::get("tray.png")?;
    let pm = tiny_skia::Pixmap::decode_png(png).ok()?;
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let mut bgra = Vec::with_capacity(pm.data().len());
    for p in pm.pixels() {
        let c = p.demultiply();
        bgra.extend_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
    }
    // AND 掩码全 0（透明度由 alpha 决定），每行按 16 位对齐
    let mask = vec![0u8; (((w + 15) / 16 * 2) * h) as usize];
    // SAFETY: `mask` 按 16 位步长分配覆盖 `w * h`，`bgra` 长度为 `w * h * 4`，两者在 `CreateIcon` 返回前均有效。
    unsafe { CreateIcon(Some(hinst()), w, h, 1, 32, mask.as_ptr(), bgra.as_ptr()).ok() }
}

impl Dlg {
    fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }

    /// 先创建新字体并替换，返回旧字体列表（由调用方在所有控件 WM_SETFONT 之后再 DeleteObject，避免 UAF）
    fn make_fonts(&mut self) -> [HFONT; 5] {
        let old = [self.font, self.bold, self.link, self.nav, self.nav_bold];
        // SAFETY: 每次调用 `CreateFontW` 时 `fw` 均为栈上有效 NUL 结尾 UTF-16 切片；旧句柄交由调用方延后释放。
        unsafe {
            let (body, bold) = ui_faces();
            let mk = |size: f32, weight: i32, underline: u32| {
                let face = if weight >= FW_BOLD.0 as i32 { bold } else { body };
                let fw: Vec<u16> = face.encode_utf16().chain(Some(0)).collect();
                CreateFontW(
                    -(size * self.scale).round() as i32,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    underline,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    FF_DONTCARE.0 as u32,
                    PCWSTR(fw.as_ptr()),
                )
            };
            self.font = mk(13.5, FW_NORMAL.0 as i32, 0);
            self.bold = mk(20.0, FW_BOLD.0 as i32, 0);
            self.link = mk(13.0, FW_NORMAL.0 as i32, 0);
            self.nav = mk(14.5, FW_NORMAL.0 as i32, 0);
            self.nav_bold = mk(14.5, FW_BOLD.0 as i32, 0);
        }
        old
    }

    fn delete_fonts(fonts: [HFONT; 5]) {
        // SAFETY: 调用方保证传入的 `HFONT` 已从所有子控件解绑且仅释放一次。
        unsafe {
            for f in fonts {
                if !f.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(f.0));
                }
            }
        }
    }

    fn font_for(&self, id: i32) -> HFONT {
        if id == ID_KEY_LINK || id == ID_TTS_LINK {
            self.link
        } else if (ID_TITLE0..ID_TITLE0 + 10).contains(&id) {
            self.bold
        } else {
            self.font
        }
    }

    /// 建一个子控件。r = 逻辑 [x, y, w, h]
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, page: u8, class: PCWSTR, text: &str, style: u32, ex: u32, id: i32, r: [f32; 4]) -> HWND {
        let t = wide(text);
        // SAFETY: `class` 与 `t` 均为有效 NUL 结尾 UTF-16 字符串，`self.hwnd` 为有效的设置父窗口句柄。
        let h = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(ex),
                class,
                PCWSTR(t.as_ptr()),
                WS_CHILD | WINDOW_STYLE(style),
                self.px(r[0]),
                self.px(r[1]),
                self.px(r[2]),
                self.px(r[3]),
                Some(self.hwnd),
                Some(HMENU(id as isize as *mut _)),
                Some(hinst()),
                None,
            )
            .unwrap_or_default()
        };
        send(h, WM_SETFONT, self.font_for(id).0 as usize, 0);
        self.ctls.push(Ctl { h, r, page });
        h
    }

    fn label(&mut self, page: u8, text: &str, r: [f32; 4]) {
        let id = ID_LABEL0 + self.ctls.len() as i32;
        self.add(page, w!("STATIC"), text, SS_CENTERIMAGE, 0, id, r);
    }

    fn hint(&mut self, page: u8, text: &str, r: [f32; 4]) {
        let id = ID_HINT0 + self.ctls.len() as i32 % 100;
        self.add(page, w!("STATIC"), text, 0, 0, id, r);
    }

    fn title(&mut self, page: u8, text: &str) {
        self.add(page, w!("STATIC"), text, 0, 0, ID_TITLE0 + page as i32, [X0, 14.0, 360.0, 26.0]);
    }

    /// 输入框：没有系统边框，父窗口画圆角外框，Edit 缩在框里面
    fn edit(&mut self, page: u8, id: i32, style: u32, r: [f32; 4]) -> HWND {
        let multi = style & ES_MULTILINE != 0;
        let inner = if multi { [r[0] + 7.0, r[1] + 4.0, r[2] - 10.0, r[3] - 7.0] } else { [r[0] + 9.0, r[1] + 4.0, r[2] - 16.0, r[3] - 8.0] };
        let auto = if multi { 0 } else { ES_AUTOHSCROLL };
        let h = self.add(page, w!("EDIT"), "", WS_TABSTOP | auto | style, 0, id, inner);
        // 系统默认的 ● 在思源黑体里又大又挤，换成小圆点 •
        if style & ES_PASSWORD != 0 { send(h, EM_SETPASSWORDCHAR, PASSWORD_DOT, 0); }
        self.frames.push(([r[0], r[1] - 2.0, r[2], r[3] + 4.0], h, page));
        h
    }

    /// 普通按钮改成自绘（圆角、主按钮橙色）；复选框保持系统样式
    fn button(&mut self, page: u8, id: i32, text: &str, style: u32, r: [f32; 4]) -> HWND {
        let style = if style == 0 || style == BS_DEFPUSHBUTTON { BS_OWNERDRAW } else { style };
        self.add(page, w!("BUTTON"), text, WS_TABSTOP | style, 0, id, r)
    }

    fn combo(&mut self, page: u8, id: i32, editable: bool, r: [f32; 4]) -> HWND {
        let kind = if editable { CBS_DROPDOWN | CBS_AUTOHSCROLL } else { CBS_DROPDOWNLIST };
        // 组合框的高度含下拉列表
        self.add(page, w!("COMBOBOX"), "", WS_TABSTOP | WS_VSCROLL | CBS_HASSTRINGS | kind, 0, id, [r[0], r[1], r[2], 260.0])
    }

    fn build(&mut self) {
        let list = self.add(
            0,
            w!("LISTBOX"),
            "",
            WS_TABSTOP | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS,
            0,
            ID_LIST,
            [10.0, 18.0, SIDE_W - 20.0, H - 36.0],
        );
        for p in PAGES {
            let w = wide(p);
            send(list, LB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        send(list, LB_SETITEMHEIGHT, 0, self.px(40.0) as isize);

        self.build_ai_page();
        self.build_voice_page();
        self.build_general_page();
        self.memo_build();
        self.report_build();

        // ---------------- 底部按钮（每页都有）
        let y = H - 50.0;
        self.button(0, ID_DEFAULTS, "恢复默认", 0, [X0, y, 100.0, 32.0]);
        self.button(0, IDOK, "保存", BS_DEFPUSHBUTTON, [W - 216.0, y, 96.0, 32.0]);
        self.button(0, IDCANCEL, "取消", 0, [W - 112.0, y, 96.0, 32.0]);
    }

    fn c(&self, id: i32) -> HWND {
        ctl(self.hwnd, id)
    }

    /// 把配置填进控件
    fn fill(&mut self, c: &Config, autostart: bool) {
        self.fill_ai_page(c);
        self.fill_voice_page(c);
        self.fill_general_page(c, autostart);
    }

    fn show_page(&mut self, idx: u8) {
        self.page = idx + 1;
        if self.page == 3 {
            self.update_roast();
            self.update_coding_hooks(None);
        }
        send(self.c(ID_LIST), LB_SETCURSEL, idx as usize, 0);
        for c in &self.ctls {
            let show = c.page == 0 || c.page == self.page;
            win::show_window(c.h, if show { SW_SHOW } else { SW_HIDE });
        }
        // 备忘录与周报页不走「保存」：「恢复默认」藏起来；若前 3 页没有未保存改动，底部只留一个「关闭」按钮免得困惑
        let instant_page = self.page >= 4;
        let show_save = !instant_page || self.dirty();
        set_text(self.c(IDCANCEL), if show_save { "取消" } else { "关闭" });
        enable(self.c(ID_DEFAULTS), !instant_page);
        enable(self.c(IDOK), show_save);
        win::show_window(self.c(ID_DEFAULTS), if instant_page { SW_HIDE } else { SW_SHOW });
        win::show_window(self.c(IDOK), if show_save { SW_SHOW } else { SW_HIDE });
        if self.page == 4 {
            win::set_timer(self.hwnd, 1, 1000);
        } else {
            win::kill_timer(self.hwnd, 1);
        }
        if self.page == 4 {
            self.memo_refresh();
        }
        if self.page == 5 {
            self.report_refresh();
        }
        // 自定义服务商没有官网链接
        self.update_ai_hints();
        // 语音页：预置音色 / 本机地址 只显示一个
        self.update_tts_enable();
        repaint(self.hwnd);
    }

    /// 从控件读回配置（在打开时的副本上改，未知字段都还在）。校验失败返回 (页, 提示)
    fn collect(&self) -> Result<(Config, bool), (u8, String)> {
        let mut c = (*config::get()).clone();
        // 别人（菜单开关、换装）在设置窗口开着时改的字段以文件为准；设置窗口只覆盖自己管的字段
        self.collect_ai_page(&mut c)?;
        self.collect_voice_page(&mut c);
        let autostart = self.collect_general_page(&mut c)?;
        Ok((c, autostart))
    }

    fn dirty(&self) -> bool {
        match self.collect() {
            Ok((c, a)) => a != self.orig_autostart || differs(&self.orig, &c),
            Err(_) => true,
        }
    }

    fn relayout(&mut self, scale: f32) {
        self.scale = scale;
        let old_fonts = self.make_fonts();
        for c in &self.ctls {
            // SAFETY: `c.h` 为当前设置窗口的子控件句柄，`GetDlgCtrlID` 仅读取控件 ID。
            let id = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDlgCtrlID(c.h) };
            // 先换新字体再挪位置（SetWindowPos 会触发重绘），最后统一销毁旧字体
            send(c.h, WM_SETFONT, self.font_for(id).0 as usize, 0);
            let r = c.r;
            win::set_window_pos(
                c.h,
                None,
                self.px(r[0]),
                self.px(r[1]),
                self.px(r[2]),
                self.px(r[3]),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        send(self.c(ID_LIST), LB_SETITEMHEIGHT, 0, self.px(40.0) as isize);
        Self::delete_fonts(old_fonts);
        if self.page == 5 {
            self.report_update_preview();
        }
        repaint(self.hwnd);
    }
}

fn with<R>(f: impl FnOnce(&mut Dlg) -> R) -> Option<R> {
    DLG.with(|c| {
        let mut g = c.try_borrow_mut().ok()?;
        g.as_mut().map(f)
    })
}

/// 菜单动作（走主窗口的菜单队列，和点菜单一样）
fn menu(id: &str) {
    super::menu::push_id(id.to_string());
}

fn save(hwnd: HWND) {
    let Some(r) = with(|d| d.collect()) else { return };
    let (c, autostart) = match r {
        Ok(x) => x,
        Err((page, msg)) => {
            with(|d| d.show_page(page));
            msgbox(hwnd, &msg, MB_OK | MB_ICONWARNING);
            return;
        }
    };
    let orig_auto = with(|d| d.orig_autostart).unwrap_or(autostart);
    if !config::replace(c) {
        msgbox(hwnd, "保存失败：写不进设置文件（%APPDATA%\\hakimi-pet\\config.json）。", MB_OK | MB_ICONWARNING);
        return;
    }
    if autostart != orig_auto {
        super::sys::set_autostart(autostart);
    }
    // 和菜单「重新加载设置」同一条路：重排提醒、启停摸鱼监督、套用大小、她说一句「设置换好了」
    menu("settings:reload");
    crate::services::audio::apply_config_volume();
    destroy(hwnd);
}

/// 关窗口。ask = 有改动时问一下要不要保存
fn close(hwnd: HWND, ask: bool) {
    if ask && with(|d| d.dirty()).unwrap_or(false) {
        let r = msgbox(hwnd, "有修改还没保存，要保存吗？", MB_YESNOCANCEL | MB_ICONQUESTION);
        if r == IDYES.0 {
            return save(hwnd);
        }
        if r != IDNO.0 {
            return;
        }
    }
    crate::services::audio::apply_config_volume();
    destroy(hwnd);
}

fn destroy(hwnd: HWND) {
    win::destroy_window(hwnd);
}

fn post_result(hwnd: isize, id: i32, tag: u64, ok: bool, text: String) {
    // 窗口已销毁则丢弃，防止句柄复用后把消息投递给无关窗口
    if HWND_ATOMIC.load(Ordering::Acquire) != hwnd {
        return;
    }
    RESULTS.lock().unwrap_or_else(|e| e.into_inner()).push((id, tag, ok, text));
    let _ = win::post_message(HWND(hwnd as *mut _), WM_RESULT, 0, 0);
}

fn on_results() {
    let rs: Vec<_> = RESULTS.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
    with(|d| {
        for (id, tag, ok, text) in rs {
            if id == ID_UPDATE_RESULT {
                if tag == d.update_gen {
                    set_text(d.c(id), &text);
                    if UPDATE_FOUND.load(Ordering::Relaxed) {
                        set_text(d.c(ID_UPDATE), "去下载新版本");
                        super::menu::refresh();
                    }
                    enable(d.c(ID_UPDATE), true);
                }
                continue;
            }
            let (want, btn, slot) = if id == ID_TEST_RESULT { (d.test_gen, ID_TEST, 0) } else { (d.play_gen, ID_PLAY, 1) };
            if tag != want {
                continue;
            }
            if id == ID_TEST_RESULT
                && let Some((t, list, chosen)) = FOUND_MODELS.lock().unwrap_or_else(|e| e.into_inner()).take()
                && t == tag
            {
                let h = d.c(ID_MODEL);
                let names: Vec<&str> = list.iter().map(String::as_str).collect();
                combo_fill(h, &names);
                match list.iter().position(|m| *m == chosen) {
                    Some(i) => combo_set(h, i),
                    None => set_text(h, &chosen),
                }
            }
            RESULT_COLOR.with(|c| {
                let mut v = c.get();
                v[slot] = if ok { 1 } else { -1 };
                c.set(v);
            });
            set_text(d.c(id), &text);
            enable(d.c(btn), true);
        }
    });
}
