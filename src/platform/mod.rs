//! 平台层（负责人：A 路「窗口与系统」）：Win32 分层窗口、消息循环、鼠标、拖拽/下落/溜达物理、
//! 托盘与右键菜单、聊天输入框、单实例、开机自启、摸鱼监督、提醒与番茄钟。
//! 公开函数签名是约定，别改名改参数；内部实现随意。
//!
//! 线程：全部在 UI 线程。别的线程只通过 EventSender（队列 + PostMessage）进来。
//! 定时：只有一个 one-shot SetTimer，每次按「下一帧 / 物理 / 提醒 / 番茄钟 / 摸鱼采样」里最早的到期时间重排，
//! 空闲时完全睡在 GetMessage 里，不忙等。
//! 重入：Handler 和平台状态各放一个 RefCell；调用 Handler 期间不持有平台状态，反之亦然。
//! 事件统一进 PENDING 队列按顺序投递，菜单动作的「平台额外动作」作为一条 After 排在 Handler 之后。
#![allow(dead_code)]

mod chat;
mod commands;
mod input;
mod memo_menu;
mod mind_menu;
mod skin_menu;
mod menu;
mod panel_icons;
mod perch;
mod power;
mod quick_panel;
mod report;
pub(crate) mod roast;
mod sense;
mod settings;
mod sys;
mod timer;
mod timers;
mod hrtimer;
pub mod ipc;
mod tool_confirm;
mod toy;
mod volume;
mod watch;
mod window;
#[cfg(test)]
mod selftest;

use crate::types::{
    AppEvent, Button, ChatInputCmd, EventSender, Frame, Handler, MenuAction, MouseEv, PerchKind, PomodoroEv, ToyCmd,
    ToyEv, ToyKind, WIN_H, WIN_W, WinCmd,
};
use chat::Chat;
use commands::{
    after, apply, import_skin_zip_and_activate, on_menu, on_update_results, pick_skin_zip, spawn_startup_update_check,
};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use timer::{rearm, rearm_with, tick};
use timers::{LocalTime, Pomodoro, Reminders};
use watch::Supervisor;
use window::{Dib, create_dib, create_main_window, work_area_at, work_area_of};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub(crate) const WM_APP_EVENT: u32 = WM_APP + 1;
pub(crate) const WM_APP_MENU: u32 = WM_APP + 2;
pub(crate) const WM_APP_SECOND: u32 = WM_APP + 3;
const WM_APP_DPI: u32 = WM_APP + 4;
const WM_APP_CLEAR_MIND: u32 = WM_APP + 5;
const WM_APP_IMPORT_SKIN: u32 = WM_APP + 6;
const WM_APP_UPDATE: u32 = WM_APP + 7;
/// 自动化/自测用：PostMessage(hwnd, WM_APP+9, i, 0) 等于点了 DEBUG_MENU[i] 那个菜单项
const WM_APP_DEBUG_MENU: u32 = WM_APP + 9;
/// 10 = 打开设置窗口，11 = 打开聊天框，12 = 导入角色包(.zip)，13 = 切回内置哈基米，14 = 打开音量调节条
const DEBUG_MENU: [&str; 15] = [
    "feed",
    "feednow",
    "game",
    "climb",
    "weather",
    "checkin",
    "status",
    "walk",
    "pat",
    "dance:",
    "settings",
    "chat",
    "skin:@import",
    "skin:hakimi",
    "vol:panel",
];
/// 自测用：PostMessage(hwnd, WM_APP+10, 0, 0) = 在她身上弹出右键菜单（截图用）
const WM_APP_DEBUG_POPUP: u32 = WM_APP + 10;
const TIMER_ID: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_POWERBROADCAST: u32 = 0x0218;
const WM_TIMECHANGE: u32 = 0x001E;
/// 备忘提醒最多隔多久重新核对一次本地时间（改了系统时间、睡眠醒来、手改 memo.json 都能跟上）
const MEMO_RECHECK: u64 = 5 * 60_000;
/// 溜达/下落的物理步长（原版 setInterval 16）
const PHYS_STEP: u64 = 16;
/// 有输入事件后最快多久补一帧
const EVENT_FRAME_GAP: u64 = 16;

static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static SCALE_BITS: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0f32
/// 系统 DPI 缩放（不含用户在设置里选的大小倍数）
static DPI_BITS: AtomicU32 = AtomicU32::new(0x3f80_0000);
static EVENT_QUEUE: Mutex<VecDeque<AppEvent>> = Mutex::new(VecDeque::new());
pub(crate) static MENU_QUEUE: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
static UPDATE_QUEUE: Mutex<VecDeque<(bool, Result<crate::services::update::UpdateCheck, String>)>> =
    Mutex::new(VecDeque::new());
static UPDATE_CHECKING: AtomicBool = AtomicBool::new(false);
/// 番茄钟结束时间（GetTickCount64 单调毫秒，计入睡眠/休眠时间），0 = 没开
static POMO_END: AtomicU64 = AtomicU64::new(0);
static MOYU_TODAY_SEC: AtomicU32 = AtomicU32::new(0);
/// 桌宠窗口顶部伸出屏幕顶边的逻辑像素数（爬在贴顶窗口上时把气泡往下挪进可见区）
static HEADROOM_BITS: AtomicU32 = AtomicU32::new(0);
/// 是否已有可复制的气泡文字
static HAS_COPYABLE_BUBBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn bubble_top_offset() -> f32 {
    f32::from_bits(HEADROOM_BITS.load(Ordering::Relaxed))
}

pub fn set_has_copyable_bubble(on: bool) {
    HAS_COPYABLE_BUBBLE.store(on, Ordering::Relaxed);
}

pub fn has_copyable_bubble() -> bool {
    HAS_COPYABLE_BUBBLE.load(Ordering::Relaxed)
}

pub fn copy_text(s: &str) -> bool {
    report::copy_text(s)
}

pub(crate) fn main_hwnd() -> Option<HWND> {
    let h = MAIN_HWND.load(Ordering::Relaxed);
    (h != 0).then_some(HWND(h as *mut _))
}

/// 自身当前可见的顶层窗口（看屏吐槽截图时临时设 WDA_EXCLUDEFROMCAPTURE，免得把桌宠/聊天框/道具/设置窗拍进图里）
pub(crate) fn own_visible_windows() -> Vec<HWND> {
    let mut out = Vec::new();
    with(|s| {
        for h in [
            Some(s.hwnd),
            s.chat.as_ref().map(|c| c.host),
            s.toy.as_ref().map(|t| t.hwnd),
            settings::hwnd(),
            tool_confirm::hwnd(),
            volume::hwnd(),
            quick_panel::hwnd(),
        ]
        .into_iter()
        .flatten()
        {
            if !h.is_invalid() && unsafe { IsWindowVisible(h).as_bool() } {
                out.push(h);
            }
        }
    });
    out
}

pub(crate) fn is_pet_visible() -> bool {
    with(|s| s.is_visible()).unwrap_or(true)
}

pub(crate) fn is_chat_open() -> bool {
    with(|s| s.chat.as_ref().is_some_and(|c| c.visible)).unwrap_or(false)
}

pub fn chat_is_focused() -> bool {
    chat::is_focused()
}

pub fn request_tool_open(target: &str) {
    tool_confirm::request_open(target);
}

pub fn open_volume_popup() {
    quick_panel::hide();
    volume::open_interactive();
}

pub fn open_volume_osd() {
    if quick_panel::is_visible() {
        quick_panel::sync_if_open();
    } else {
        volume::open_osd();
    }
}

pub fn sync_volume_ui() {
    menu::refresh();
    volume::sync_if_open();
    quick_panel::sync_if_open();
    settings::sync_external_volume();
}

pub(crate) fn trigger_action(a: MenuAction) {
    on_menu(a);
    pump();
}

pub fn push_menu_id(id: &str) {
    menu::push_id(id.to_string());
}

pub fn start_pomodoro_quiet(minutes: u32) {
    with(|s| {
        let p = Pomodoro::start(minutes, pomo_now_ms());
        POMO_END.store(p.end, Ordering::Relaxed);
        s.pomodoro = Some(p);
    });
    menu::refresh();
    quick_panel::sync_if_open();
}

pub fn stop_pomodoro_quiet() {
    with(|s| {
        s.pomodoro = None;
    });
    POMO_END.store(0, Ordering::Relaxed);
    menu::refresh();
    quick_panel::sync_if_open();
}

pub(crate) fn current_scale() -> f32 {
    f32::from_bits(SCALE_BITS.load(Ordering::Relaxed))
}

thread_local! {
    /// 外部事件限流（platform/ipc.rs）
    static EXT_THROTTLE: RefCell<ipc::Throttle> = RefCell::new(ipc::Throttle::default());
    /// 全屏程序（游戏等）在前台时是我们把她藏起来的：退出全屏再放出来；主人自己藏的不管
    static FS_HIDDEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// 系统睡眠/挂起期间停掉帧定时器（PBT_APMSUSPEND → true，PBT_APMRESUME* → false）
    static SUSPENDED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 全屏自动隐藏：(现在全屏没有, 她现在可见没有, 之前是不是全屏藏的) → (要不要改可见性, 新标记)
fn fs_autohide(fs: bool, visible: bool, hidden_by_fs: bool) -> (Option<bool>, bool) {
    match (fs, visible, hidden_by_fs) {
        (true, true, _) => (Some(false), true),
        (true, false, h) => (None, h),
        (false, _, true) => (Some(true), false),
        (false, _, false) => (None, false),
    }
}

fn apply_fs_autohide(fs: bool) {
    let visible = with(|s| s.is_visible()).unwrap_or(true);
    // 设置里关了：不再藏；之前藏着的放出来
    let fs = fs && crate::core::config::get().fullscreen_hide;
    let (act, flag) = fs_autohide(fs, visible, FS_HIDDEN.with(|c| c.get()));
    FS_HIDDEN.with(|c| c.set(flag));
    if let Some(on) = act {
        crate::core::log::trace(&format!("fullscreen autohide: visible={on}"));
        with(|s| s.set_visible(on));
        menu::refresh();
    }
}

/// 单调毫秒时钟（起点 1000ms，永不回拨、永不为 0），驱动帧循环/物理/提醒间隔
pub(crate) fn now_ms() -> u64 {
    static ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    1_000 + ORIGIN.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// 番茄钟专用单调毫秒时钟：Windows GetTickCount64 明确计入 S3 睡眠和 S4 休眠时间，且不受手动改系统时间影响
pub(crate) fn pomo_now_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }.max(1)
}

/// 任意线程：把事件送回 UI 线程
pub(crate) fn post_event(ev: AppEvent) {
    EVENT_QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push_back(ev);
    if let Some(h) = main_hwnd() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_APP_EVENT, WPARAM(0), LPARAM(0));
        }
    }
}

// ---------------------------------------------------------------- 公开接口

/// 创建窗口、托盘，跑消息循环直到退出。
/// make 拿到 EventSender（内部 PostMessage 到 UI 线程）后构造 Handler。
pub fn run(make: impl FnOnce(EventSender) -> Box<dyn Handler>) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // ShellExecuteW / SHGetKnownFolderPath 推荐 UI 线程开启 STA COM
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED | windows::Win32::System::Com::COINIT_DISABLE_OLE1DDE,
        );
    }
    // 只允许开一只哈基米；第二个实例通知第一个后直接退出（不构造 Handler）
    let Some(_mutex) = sys::single_instance(WM_APP_SECOND) else {
        crate::core::log::log("second instance, exit");
        return;
    };
    crate::core::save::cleanup_stale_tmps();
    crate::core::session::begin();
    let Some(hwnd) = create_main_window() else {
        crate::core::log::log("create window failed");
        crate::core::session::end();
        return;
    };
    MAIN_HWND.store(hwnd.0 as isize, Ordering::Relaxed);

    let dpi = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
    let dpi = if dpi > 0.0 { dpi } else { 1.0 };
    DPI_BITS.store(dpi.to_bits(), Ordering::Relaxed);
    // 实际缩放 = 系统 DPI × 设置里的「哈基米大小」
    let scale = dpi * crate::core::config::get().scale;
    SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);
    let w = (WIN_W as f32 * scale).round() as i32;
    let h = (WIN_H as f32 * scale).round() as i32;
    // 屏幕偏右的位置，不挤在托盘时钟旁边
    let wa = work_area_at(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
    let x = (wa.left as f32 + (wa.right - wa.left) as f32 * 0.62 - w as f32 / 2.0).round() as i32;
    let y = wa.bottom - h;
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
    }

    let tx = EventSender::new(post_event);
    let handler = make(tx);
    HANDLER.with(|c| *c.borrow_mut() = Some(handler));

    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default() };
    let chat = Chat::new(hwnd, hinst, scale);
    let now = now_ms();
    let cfg = crate::core::config::get();
    STATE.with(|c| {
        *c.borrow_mut() = Some(Plat {
            hwnd,
            scale,
            x,
            y,
            w,
            h,
            dib: None,
            walk: None,
            fall: None,
            phys_last: now,
            phys_acc: 0,
            drag_off: (0, 0),
            next_frame: now,
            last_frame: 0,
            reminders: Reminders::schedule(&cfg.reminders, now),
            pomodoro: None,
            last_pomo_left: None,
            sup: Supervisor::new(LocalTime::now().day_key()),
            watch_next: cfg.moyu.enabled.then_some(now + watch::STEP as u64 * 1000),
            dbl_pending: false,
            tracking: false,
            chat,
            quitting: false,
            shown_once: false,
            hop: None,
            perch: None,
            toy: None,
            cursor_poll: 0,
            cursor_next: 0,
            last_cursor: (i32::MIN, i32::MIN),
        })
    });
    menu::init();
    roast::sync_hotkey(hwnd);
    hrtimer::init();
    rearm();
    spawn_startup_update_check();

    unsafe {
        let mut msg = MSG::default();
        if let Some(t) = hrtimer::handle() {
            // 高精度定时器到点 = 一次 tick；其余照常分发消息
            'pump: loop {
                let r = MsgWaitForMultipleObjectsEx(Some(&[t]), windows::Win32::System::Threading::INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                if r == windows::Win32::Foundation::WAIT_FAILED {
                    // 句柄异常时回退到阻塞 GetMessage，防止 100% CPU 空转
                    if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        break 'pump;
                    }
                    if !settings::dialog_message(&msg) && !roast::dialog_message(&msg) && !tool_confirm::dialog_message(&msg) {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    continue;
                }
                if r == windows::Win32::Foundation::WAIT_OBJECT_0 {
                    tick();
                }
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        break 'pump;
                    }
                    // 设置窗口 / 看屏吐槽确认框 / 工具打开确认框：Tab 切换、回车确认、Esc 取消
                    if settings::dialog_message(&msg) || roast::dialog_message(&msg) || tool_confirm::dialog_message(&msg) {
                        continue;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        } else {
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if settings::dialog_message(&msg) || roast::dialog_message(&msg) || tool_confirm::dialog_message(&msg) {
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    menu::shutdown();
    STATE.with(|c| c.borrow_mut().take());
    HANDLER.with(|c| c.borrow_mut().take());
    MAIN_HWND.store(0, Ordering::Relaxed);
}

/// 番茄钟剩余分钟，没开返回 None
pub fn pomodoro_left() -> Option<u32> {
    let end = POMO_END.load(Ordering::Relaxed);
    (end != 0).then(|| timers::minutes_left(end, pomo_now_ms()))
}

/// 今天摸鱼了几分钟；摸鱼监督关闭时返回 None
pub fn moyu_today() -> Option<u32> {
    if !crate::core::config::get().moyu.enabled {
        return None;
    }
    Some((MOYU_TODAY_SEC.load(Ordering::Relaxed) as f64 / 60.0).round() as u32)
}

/// 用资源管理器 / 默认程序打开文件或文件夹（ShellExecuteW）
pub fn open_path(path: &std::path::Path) {
    sys::open_path(path)
}

/// 当前是否有录屏 / 直播软件在运行（2 秒缓存，供行为层直播隐私保护模式查询）
pub fn is_recording() -> bool {
    roast::is_recording()
}

// ---------------------------------------------------------------- 状态

struct Walk {
    /// 在追道具（走完发 Toy(Reached) 而不是 WalkDone）
    chase: bool,
    dir: i32,
    speed: f32,
    distance: f32,
    moved: f32,
    xf: f32,
    min_x: f32,
    max_x: f32,
}

/// 跳上窗口/屏幕边的抛物线
struct Hop {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    t0: u64,
    dur: u64,
    arc: f32,
    kind: PerchKind,
    target: Option<(HWND, perch::R)>,
}

/// 正坐在某个窗口上沿
struct Perch {
    hwnd: HWND,
    rect: perch::R,
    next: u64,
}

const PERCH_CHECK: u64 = 250;

struct Fall {
    vy: f32,
    xf: f32,
    yf: f32,
    floor: f32,
}

struct Plat {
    hwnd: HWND,
    scale: f32,
    /// 窗口位置/大小（物理像素）
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dib: Option<Dib>,
    walk: Option<Walk>,
    fall: Option<Fall>,
    phys_last: u64,
    phys_acc: u64,
    /// 左键按下时光标相对窗口左上角的偏移
    drag_off: (i32, i32),
    next_frame: u64,
    last_frame: u64,
    reminders: Reminders,
    pomodoro: Option<Pomodoro>,
    last_pomo_left: Option<u32>,
    sup: Supervisor,
    watch_next: Option<u64>,
    dbl_pending: bool,
    tracking: bool,
    chat: Option<Chat>,
    quitting: bool,
    shown_once: bool,
    hop: Option<Hop>,
    perch: Option<Perch>,
    toy: Option<toy::Toy>,
    /// 光标轮询间隔（0 = 关）
    cursor_poll: u32,
    cursor_next: u64,
    last_cursor: (i32, i32),
}

enum Pending {
    Ev(AppEvent),
    /// Handler 处理完这个菜单动作之后，平台层自己要做的事
    After(MenuAction),
}

thread_local! {
    static STATE: RefCell<Option<Plat>> = const { RefCell::new(None) };
    static HANDLER: RefCell<Option<Box<dyn Handler>>> = RefCell::new(None);
    static PENDING: RefCell<VecDeque<Pending>> = const { RefCell::new(VecDeque::new()) };
    static PUMPING: Cell<bool> = const { Cell::new(false) };
    static QUITTING: Cell<bool> = const { Cell::new(false) };
}

/// 借平台状态（重入时借不到就返回 None）
fn with<R>(f: impl FnOnce(&mut Plat) -> R) -> Option<R> {
    STATE.with(|c| {
        let mut g = c.try_borrow_mut().ok()?;
        g.as_mut().map(f)
    })
}

fn with_handler<R>(f: impl FnOnce(&mut dyn Handler) -> R) -> Option<R> {
    HANDLER.with(|c| {
        let mut g = c.try_borrow_mut().ok()?;
        g.as_mut().map(|h| f(h.as_mut()))
    })
}

fn emit(ev: AppEvent) {
    PENDING.with(|q| q.borrow_mut().push_back(Pending::Ev(ev)));
}

/// 依次把待投递事件交给 Handler，执行它返回的 WinCmd
fn pump() {
    if PUMPING.with(|p| p.replace(true)) {
        return;
    }
    let mut any = false;
    while let Some(p) = PENDING.with(|q| q.borrow_mut().pop_front()) {
        if QUITTING.with(|q| q.get()) {
            continue;
        }
        any = true;
        match p {
            Pending::Ev(ev) => {
                let mut out = Vec::new();
                with_handler(|h| h.event(ev, &mut out));
                apply(out);
            }
            Pending::After(a) => after(a),
        }
    }
    if any {
        // 有事发生：尽快补一帧，让画面跟上
        with(|s| s.next_frame = s.next_frame.min((s.last_frame + EVENT_FRAME_GAP).max(now_ms())));
    }
    PUMPING.with(|p| p.set(false));
    rearm();
}

thread_local! {
    /// 备忘录轮询节流（至多每秒查一次，睡眠醒来/改时间立即清零）
    static MEMO_NEXT: Cell<u64> = const { Cell::new(0) };
    /// 主窗口左键是否处于按下/捕获中（配合 WM_CAPTURECHANGED 防止拖动卡死）
    static LEFT_DOWN: Cell<bool> = const { Cell::new(false) };
}

fn do_quit() {
    if QUITTING.with(|q| q.replace(true)) {
        return;
    }
    with(|s| s.quitting = true);
    if let Some(h) = main_hwnd() {
        roast::shutdown(h);
    } else {
        roast::close_existing();
    }
    tool_confirm::close_existing();
    volume::shutdown();
    quick_panel::shutdown();
    settings::close_now();
    hrtimer::close();
    with_handler(|h| h.quit());
    crate::core::session::end();
    menu::shutdown();
    let old_toy = with(|s| s.toy.take()).flatten();
    drop(old_toy);
    let hwnd = with(|s| {
        s.chat = None;
        s.hwnd
    });
    if let Some(h) = hwnd {
        unsafe {
            let _ = KillTimer(Some(h), TIMER_ID);
            let _ = DestroyWindow(h);
        }
    }
}

/// 聊天输入框里有没有打了字（行为层用：空输入框遇到别的动作就顺手关掉，有字就留着）
pub fn chat_has_text() -> bool { chat::has_text() }

/// 聊天框里按了 Esc / 点了「×」
pub(crate) fn chat_escape() {
    with(|s| {
        if let Some(c) = s.chat.as_mut() {
            c.close();
        }
    });
    post_event(AppEvent::ChatCancel);
}

#[cfg(test)]
mod pomo_clock_tests {
    use super::*;

    #[test]
    fn pomodoro_left_uses_same_clock_as_start() {
        let prev = POMO_END.load(Ordering::Relaxed);
        let p = Pomodoro::start(25, pomo_now_ms());
        POMO_END.store(p.end, Ordering::Relaxed);
        let left = pomodoro_left();
        POMO_END.store(prev, Ordering::Relaxed);
        assert_eq!(left, Some(25));
    }
}

#[cfg(test)]
mod fs_autohide_tests {
    use super::fs_autohide;

    #[test]
    fn hides_in_fullscreen_and_comes_back() {
        // 进全屏：可见 → 藏起来并记下是我们藏的
        assert_eq!(fs_autohide(true, true, false), (Some(false), true));
        // 全屏期间保持
        assert_eq!(fs_autohide(true, false, true), (None, true));
        // 退出全屏 → 放出来
        assert_eq!(fs_autohide(false, false, true), (Some(true), false));
    }

    #[test]
    fn leaves_manual_hide_alone() {
        // 主人自己藏的：进全屏、出全屏都不动
        assert_eq!(fs_autohide(true, false, false), (None, false));
        assert_eq!(fs_autohide(false, false, false), (None, false));
    }

    #[test]
    fn paused_wakeup_only_keeps_reminders_pomo_memo_and_probe() {
        // 手动隐藏且无提醒/番茄钟/备忘/摸鱼 → 完全停掉定时器
        assert_eq!(super::timer::paused_wakeup_due(1000, None, None, None, None, false), None);
        // 有提醒/番茄钟时按最早截止时间唤醒
        assert_eq!(super::timer::paused_wakeup_due(1000, Some(60_000), Some(15_000), Some(30_000), None, false), Some(15_000));
        // 全屏自动隐藏或锁屏时保留 2 秒恢复探测
        assert_eq!(super::timer::paused_wakeup_due(1000, Some(60_000), None, None, None, true), Some(3000));
    }
}
