//! 省电探测（伪 Live2D 用）：她被藏起来/最小化、前台是全屏程序（游戏、全屏视频）、锁屏，
//! 或者笔记本在用电池时，告诉渲染层把灵动效果关掉、退回老的低帧率（render::live::set_low_power）。
//! 每 PROBE_MS 在 UI 线程里查一次，几次 user32 调用，不起线程。
use std::cell::Cell;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, IsIconic, WS_CAPTION,
    WS_THICKFRAME,
};

const PROBE_MS: u64 = 2000;

thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(0) };
    static LAST_FS: Cell<(u64, bool)> = const { Cell::new((0, false)) };
    static LAST_LOCKED: Cell<bool> = const { Cell::new(false) };
}

/// 纯函数：当前是否应该完全停掉帧定时器（只留提醒/番茄钟/备忘等低频唤醒）
pub fn should_pause_frames(visible: bool, fullscreen: bool, locked: bool, suspended: bool) -> bool {
    !visible || fullscreen || locked || suspended
}

/// 最近一次探测到的全屏状态
pub fn is_fullscreen_cached() -> bool {
    LAST_FS.with(|c| c.get().1)
}

/// 最近一次探测到的锁屏 / 安全桌面状态
pub fn is_locked_cached() -> bool {
    LAST_LOCKED.with(|c| c.get())
}

/// 通过 OpenInputDesktop 判断是否处于 Windows 锁屏 / UAC 安全桌面（不会在普通无焦点桌面误判）
fn is_workstation_locked() -> bool {
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, OpenInputDesktop};
    // SAFETY: OpenInputDesktop 返回有效桌面句柄时立即 CloseDesktop 释放
    unsafe {
        match OpenInputDesktop(
            windows::Win32::System::StationsAndDesktops::DESKTOP_CONTROL_FLAGS(0),
            false,
            windows::Win32::System::StationsAndDesktops::DESKTOP_SWITCHDESKTOP,
        ) {
            Ok(h) => {
                let _ = CloseDesktop(h);
                false
            }
            Err(_) => true,
        }
    }
}

/// tick 里调用：到点了就探测一次并更新 render::live 的省电标志
pub fn maybe_probe(now: u64, pet: HWND) {
    if NEXT.with(|n| n.get()) > now { return; }
    NEXT.with(|n| n.set(now + PROBE_MS));
    let (low, fs, locked) = probe(pet);
    LAST_FS.with(|c| c.set((now, fs)));
    LAST_LOCKED.with(|c| c.set(locked));
    crate::render::live::set_low_power(low);
}

fn probe(pet: HWND) -> (bool, bool, bool) {
    let locked = is_workstation_locked();
    // SAFETY: 在 UI 线程查询前台窗口与桌宠窗口可见/最小化状态，fg 经非空校验后传入 is_fullscreen。
    unsafe {
        let fg = GetForegroundWindow();
        let fs = !locked && !fg.is_invalid() && fg != pet && is_fullscreen(fg, pet);
        if !super::win::is_window_visible(pet) || IsIconic(pet).as_bool() {
            return (true, fs, locked);
        }
        if locked || fg.is_invalid() {
            return (true, false, locked);
        }
        if fs {
            return (true, true, false);
        }
    }
    (on_battery(), false, false)
}

/// 前台窗口盖住了她所在的整个显示器（不是任务栏/桌面，也不误判自动隐藏任务栏下的普通最大化窗口）。
/// 结合 SHQueryUserNotificationState 兜底 D3D 独占全屏、演示模式以及 F11 保留窗口样式的全屏程序。
unsafe fn is_fullscreen(fg: HWND, pet: HWND) -> bool {
    // SAFETY: SHQueryUserNotificationState 无前置条件，只读查询 Shell 通知状态。
    let quns = unsafe { SHQueryUserNotificationState() }.ok();
    if matches!(quns, Some(QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)) {
        return true;
    }
    let mut cls = [0u16; 32];
    // SAFETY: cls 为栈上可写 UTF-16 缓冲区，GetClassNameW 不会越界写入。
    let n = unsafe { GetClassNameW(fg, &mut cls) } as usize;
    let cls = String::from_utf16_lossy(&cls[..n.min(cls.len())]);
    if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { return false; }
    // 普通桌面态（非 QUNS_BUSY）下，排除带标准标题栏+可调边框的窗口，避免把自动隐藏任务栏时的最大化误判为全屏；
    // 若 Shell 已判定为 QUNS_BUSY（如 F11 全屏但未去掉样式位），则放行后续尺寸覆盖校验。
    // SAFETY: GetWindowLongW 只读查询窗口样式，无效句柄由 Win32 返回 0。
    let style = unsafe { GetWindowLongW(fg, GWL_STYLE) } as u32;
    if quns != Some(QUNS_BUSY) && (style & WS_CAPTION.0) == WS_CAPTION.0 && (style & WS_THICKFRAME.0) != 0 {
        return false;
    }
    // SAFETY: MonitorFromWindow 仅按句柄查询最近显示器，无指针解引用。
    let mon = unsafe { MonitorFromWindow(pet, MONITOR_DEFAULTTONEAREST) };
    // SAFETY: MonitorFromWindow 仅按句柄查询前台窗口所在显示器。
    let fg_mon = unsafe { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
    if fg_mon != mon { return false; }
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: mi 为栈上可写 MONITORINFO 且已设置正确的 cbSize。
    let got_mi = unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool();
    if !got_mi { return false; }
    let mut r = RECT::default();
    // SAFETY: r 为栈上可写 RECT，传入字节长度与 size_of::<RECT>() 严格一致。
    let got_dwm = unsafe {
        DwmGetWindowAttribute(fg, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32).is_ok()
    };
    if !got_dwm {
        // SAFETY: r 为栈上可写 RECT，GetWindowRect 仅写入窗口外接矩形。
        let got_rect = unsafe { GetWindowRect(fg, &mut r) }.is_ok();
        if !got_rect { return false; }
    }
    covers(&r, &mi.rcMonitor)
}

/// 前台是不是全屏程序（不算她自己）。若 power 刚刚探测过则直接复用结果，省掉重复 Win32 查询
pub unsafe fn fullscreen_now(now: u64, pet: HWND) -> bool {
    let (t, fs) = LAST_FS.with(|c| c.get());
    if t > 0 && now.saturating_sub(t) < PROBE_MS {
        return fs;
    }
    // SAFETY: GetForegroundWindow 无前置条件，安全返回当前前台窗口句柄。
    let fg = unsafe { GetForegroundWindow() };
    let fs = if !fg.is_invalid() && fg != pet {
        // SAFETY: fg 已通过非空校验且非桌宠自身，安全查询其全屏状态。
        unsafe { is_fullscreen(fg, pet) }
    } else {
        false
    };
    LAST_FS.with(|c| c.set((now, fs)));
    fs
}

fn covers(r: &RECT, m: &RECT) -> bool { r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom }

fn on_battery() -> bool {
    let mut st = SYSTEM_POWER_STATUS::default();
    // ACLineStatus：0 = 电池，1 = 插电，255 = 未知（台式机）
    // SAFETY: st 为栈上可写 SYSTEM_POWER_STATUS，由 Win32 写入当前电源状态。
    let ok = unsafe { GetSystemPowerStatus(&mut st) }.is_ok();
    ok && st.ACLineStatus == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_monitor() {
        let m = RECT { left: 0, top: 0, right: 2560, bottom: 1440 };
        assert!(covers(&RECT { left: 0, top: 0, right: 2560, bottom: 1440 }, &m));
        assert!(covers(&RECT { left: -8, top: -8, right: 2568, bottom: 1448 }, &m));
        // 最大化（让出任务栏）不算全屏
        assert!(!covers(&RECT { left: -8, top: -8, right: 2568, bottom: 1392 }, &m));
        assert!(!covers(&RECT { left: 100, top: 100, right: 900, bottom: 700 }, &m));
    }

    #[test]
    fn pauses_frames_when_hidden_fullscreen_locked_or_suspended() {
        assert!(!should_pause_frames(true, false, false, false));
        assert!(should_pause_frames(false, false, false, false));
        assert!(should_pause_frames(true, true, false, false));
        assert!(should_pause_frames(true, false, true, false));
        assert!(should_pause_frames(true, false, false, true));
    }
}
