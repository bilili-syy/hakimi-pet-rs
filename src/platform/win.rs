//! 常用 Win32 UI/系统调用的安全封装，集中收口 `unsafe` 边界并统一记录不变量。
#![allow(dead_code)]
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, RECT, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetClientRect, GetCursorPos, IsWindow, IsWindowVisible, KillTimer, PostMessageW, SET_WINDOW_POS_FLAGS,
    SHOW_WINDOW_CMD, SetTimer, SetWindowPos, ShowWindow,
};

/// 读取本机当前本地时间（`GetLocalTime` 仅写入栈上 `SYSTEMTIME` 值返回）。
pub(crate) fn local_time() -> SYSTEMTIME {
    // SAFETY: GetLocalTime 无前置条件，直接按值返回系统本地时间结构。
    unsafe { GetLocalTime() }
}

/// 获取当前可执行模块的 `HINSTANCE`。
pub(crate) fn module_handle() -> HINSTANCE {
    // SAFETY: 传入 None 查询当前进程主模块句柄，不持有借用指针。
    unsafe { GetModuleHandleW(None).map(Into::into).unwrap_or_default() }
}

/// 判断窗口句柄是否仍指向有效窗口。
pub(crate) fn is_window(hwnd: HWND) -> bool {
    // SAFETY: IsWindow 可安全接收任意 HWND 并检查其有效性。
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

/// 判断窗口是否处于可见状态。
pub(crate) fn is_window_visible(hwnd: HWND) -> bool {
    // SAFETY: IsWindowVisible 接收有效或已失效的 HWND 均不会导致未定义行为。
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

/// 显示/隐藏窗口。
pub(crate) fn show_window(hwnd: HWND, cmd: SHOW_WINDOW_CMD) -> bool {
    // SAFETY: ShowWindow 仅操作窗口可见状态，无效句柄由 Win32 安全拒绝。
    unsafe { ShowWindow(hwnd, cmd).as_bool() }
}

/// 标记整个客户区需要重绘。
pub(crate) fn invalidate(hwnd: HWND, erase: bool) {
    // SAFETY: InvalidateRect 的矩形参数为 None 表示整窗客户区，不解引用外部指针。
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, erase);
    }
}

/// 异步投递窗口消息。
pub(crate) fn post_message(hwnd: HWND, msg: u32, wp: usize, lp: isize) -> bool {
    // SAFETY: PostMessageW 将整数参数按值入队到目标窗口消息队列。
    unsafe { PostMessageW(Some(hwnd), msg, WPARAM(wp), LPARAM(lp)).is_ok() }
}

/// 安排窗口定时器。
pub(crate) fn set_timer(hwnd: HWND, id: usize, ms: u32) {
    // SAFETY: 不传回调指针（None），定时到期时由 Win32 派发 WM_TIMER。
    unsafe {
        SetTimer(Some(hwnd), id, ms, None);
    }
}

/// 取消窗口定时器。
pub(crate) fn kill_timer(hwnd: HWND, id: usize) {
    // SAFETY: KillTimer 取消指定定时器 ID，不存在时仅返回错误。
    unsafe {
        let _ = KillTimer(Some(hwnd), id);
    }
}

/// 销毁窗口。
pub(crate) fn destroy_window(hwnd: HWND) {
    // SAFETY: 仅在 UI 线程销毁所属窗口，已销毁句柄由 Win32 安全忽略。
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// 移动或调整窗口尺寸与 Z 序。
pub(crate) fn set_window_pos(
    hwnd: HWND,
    after: Option<HWND>,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: SET_WINDOW_POS_FLAGS,
) {
    // SAFETY: SetWindowPos 仅接收值类型坐标与句柄参数。
    unsafe {
        let _ = SetWindowPos(hwnd, after, x, y, cx, cy, flags);
    }
}

/// 设置键盘输入焦点。
pub(crate) fn set_focus(hwnd: HWND) {
    // SAFETY: SetFocus 接收有效窗口句柄并在 UI 线程切换焦点。
    unsafe {
        let _ = SetFocus(Some(hwnd));
    }
}

/// 捕获鼠标输入到指定窗口。
pub(crate) fn set_capture(hwnd: HWND) {
    // SAFETY: SetCapture 在 UI 线程中将鼠标捕获绑定到所属窗口。
    unsafe {
        let _ = SetCapture(hwnd);
    }
}

/// 释放当前线程的鼠标捕获。
pub(crate) fn release_capture() {
    // SAFETY: ReleaseCapture 无参数，释放当前线程鼠标捕获。
    unsafe {
        let _ = ReleaseCapture();
    }
}

/// 请求在鼠标离开窗口客户区时接收 `WM_MOUSELEAVE`。
pub(crate) fn track_mouse_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: tme 为栈上有效初始化结构体，cbSize 与结构体字节大小一致。
    unsafe {
        let _ = TrackMouseEvent(&mut tme);
    }
}

/// 获取当前全局屏幕光标坐标。
pub(crate) fn cursor_pos() -> Option<POINT> {
    let mut pt = POINT::default();
    // SAFETY: pt 为栈上可写 POINT，GetCursorPos 成功时写入屏幕坐标。
    unsafe { GetCursorPos(&mut pt).ok().map(|()| pt) }
}

/// 获取窗口客户区矩形。
pub(crate) fn client_rect(hwnd: HWND) -> RECT {
    let mut rc = RECT::default();
    // SAFETY: rc 为栈上可写 RECT，由 Win32 写入客户区范围。
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    rc
}

/// 获取窗口所在显示器的 DPI 缩放倍数（96 DPI = 1.0）。
pub(crate) fn dpi_scale(hwnd: HWND) -> f32 {
    // SAFETY: GetDpiForWindow / GetDpiForSystem 均为无副作用只读查询。
    let dpi = unsafe {
        let d = if !hwnd.is_invalid() { GetDpiForWindow(hwnd) } else { 0 };
        if d > 0 { d } else { GetDpiForSystem().max(96) }
    };
    (dpi as f32 / 96.0).max(1.0)
}
