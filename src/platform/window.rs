//! 主窗口创建、DIB 缓冲、分层窗口 `UpdateLayeredWindow` 贴图、位置与多屏/DPI 管理。
use super::*;

pub(super) struct Dib {
    pub(super) dc: HDC,
    pub(super) bmp: HBITMAP,
    pub(super) old: HGDIOBJ,
    pub(super) bits: *mut u8,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: dc/bmp/old 由 create_dib 配对创建，仅在 Drop 时恢复旧位图并释放一次。
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

pub(in crate::platform) fn work_area_of(hwnd: HWND) -> RECT {
    // SAFETY: mi 为栈上初始化且 cbSize 正确的 MONITORINFO，只读查询窗口所在显示器工作区。
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        }
    }
}

pub(in crate::platform) fn work_area_at(pt: POINT, flag: windows::Win32::Graphics::Gdi::MONITOR_FROM_FLAGS) -> RECT {
    // SAFETY: mi 为栈上初始化且 cbSize 正确的 MONITORINFO，只读查询指定坐标所在显示器工作区。
    unsafe {
        let mon = MonitorFromPoint(pt, flag);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: 1920, bottom: 1080 }
        }
    }
}

impl Plat {
    pub(super) fn work_area(&self) -> RECT {
        work_area_at(POINT { x: self.x + self.w / 2, y: self.y + self.h / 2 }, MONITOR_DEFAULTTONEAREST)
    }

    pub(super) fn update_headroom(&self) {
        let wa = self.work_area();
        let clip_px = (wa.top - self.y).max(0) as f32;
        let logical = if self.scale > 0.1 { clip_px / self.scale } else { 0.0 };
        HEADROOM_BITS.store(logical.to_bits(), Ordering::Relaxed);
    }

    pub(super) fn is_visible(&self) -> bool {
        win::is_window_visible(self.hwnd)
    }

    pub(super) fn set_visible(&mut self, on: bool) {
        win::show_window(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if on {
            self.shown_once = true;
            self.next_frame = now_ms();
            self.layout_chat();
        } else {
            self.toy = None;
            volume::hide();
            quick_panel::hide();
        }
        if let Some(c) = &self.chat {
            c.show_with_pet(on);
        }
    }

    pub(super) fn layout_chat(&self) {
        if let Some(c) = &self.chat
            && c.visible
        {
            c.layout(self.x, self.y, self.h);
        }
    }

    pub(super) fn move_to(&mut self, x: i32, y: i32) {
        if (x, y) == (self.x, self.y) {
            return;
        }
        self.x = x;
        self.y = y;
        self.update_headroom();
        win::set_window_pos(self.hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        self.layout_chat();
        volume::follow_pet();
        quick_panel::follow_pet();
    }

    pub(super) fn call_to_center(&mut self) {
        self.walk = None;
        self.fall = None;
        self.hop = None;
        self.perch = None;
        // 多屏时优先来到鼠标当前所在的屏幕，真正做到「叫她过来找我」
        let wa = if let Some(pt) = win::cursor_pos() {
            work_area_at(pt, MONITOR_DEFAULTTONEAREST)
        } else {
            self.work_area()
        };
        let x = (wa.left as f32 + (wa.right - wa.left) as f32 * 0.62 - self.w as f32 / 2.0).round() as i32;
        self.move_to(x, wa.bottom - self.h);
        self.set_visible(true);
    }

    pub(super) fn set_scale(&mut self, scale: f32) {
        if (scale - self.scale).abs() < f32::EPSILON {
            return;
        }
        self.scale = scale;
        SCALE_BITS.store(scale.to_bits(), Ordering::Relaxed);
        self.update_headroom();
        if let Some(c) = self.chat.as_mut() {
            c.set_scale(scale);
        }
        self.next_frame = now_ms();
    }

    /// 把一帧（预乘 BGRA）贴到分层窗口
    pub(super) fn blit(&mut self, f: &Frame) {
        let (fw, fh) = (f.w as i32, f.h as i32);
        let Some(need) = (fw > 0 && fh > 0)
            .then(|| (fw as usize).checked_mul(fh as usize).and_then(|n| n.checked_mul(4)))
            .flatten()
        else {
            return;
        };
        if f.bgra.len() < need {
            return;
        }
        if self.dib.as_ref().is_none_or(|d| d.w != fw || d.h != fh) {
            self.dib = None;
            self.dib = create_dib(fw, fh);
        }
        let Some(dib) = &self.dib else { return };
        // SAFETY: 已校验 f.bgra.len() >= need 且 dib 缓冲大小为 fw*fh*4 字节，与 f.bgra 内存不重叠。
        unsafe {
            std::ptr::copy_nonoverlapping(f.bgra.as_ptr(), dib.bits, need);
        }
        // 尺寸变了（DPI 变化）：以脚底中点为锚；若正在拖拽则按比例缩放 drag_off 防止跳动
        if (fw, fh) != (self.w, self.h) {
            if LEFT_DOWN.with(|d| d.get()) && self.w > 0 && self.h > 0 {
                self.drag_off = (
                    (self.drag_off.0 as f32 * fw as f32 / self.w as f32).round() as i32,
                    (self.drag_off.1 as f32 * fh as f32 / self.h as f32).round() as i32,
                );
            }
            self.x += (self.w - fw) / 2;
            self.y += self.h - fh;
            self.w = fw;
            self.h = fh;
            self.update_headroom();
        }
        let dst = POINT { x: self.x, y: self.y };
        let size = SIZE { cx: fw, cy: fh };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: dst/size/src/blend 均为当前栈帧有效引用，dib.dc 为有效 32 位 BGRA DIB 内存 DC。
        let r = unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(dib.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        };
        // 只在出错状态变化时记一笔，免得每帧刷日志
        static ULW_FAILING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if ULW_FAILING.swap(r.is_err(), Ordering::Relaxed) != r.is_err() {
            match &r {
                Err(e) => crate::core::log::log(&format!(
                    "UpdateLayeredWindow failed: {e} (frame {fw}x{fh} at {},{})",
                    self.x, self.y
                )),
                Ok(()) => crate::core::log::log("UpdateLayeredWindow ok again"),
            }
        }
        self.layout_chat();
        if !self.shown_once {
            self.set_visible(true);
        }
    }

    /// 她嘴巴的屏幕位置（立绘 400×587 里约 (168, 235)，盒子 200×293 在窗口 (20, 67)）
    pub(super) fn mouth(&self) -> (i32, i32) {
        (self.x + (104.0 * self.scale) as i32, self.y + (185.0 * self.scale) as i32)
    }
}

pub(super) fn create_dib(w: i32, h: i32) -> Option<Dib> {
    // SAFETY: 在 UI 线程创建兼容内存 DC 与 32 位自上而下 DIB Section，任一失败路径均对称释放已建 GDI 资源。
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // 自上而下
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, HGDIOBJ(bmp.0));
        Some(Dib { dc, bmp, old, bits: bits as *mut u8, w, h })
    }
}

pub(super) fn create_main_window() -> Option<HWND> {
    // SAFETY: 在 UI 线程注册窗口类、创建主分层窗口并开启文件拖放，所有字符串与回调指针均为静态有效。
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(input::wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: sys::WINDOW_CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return None;
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            sys::WINDOW_CLASS,
            w!("哈基米"),
            WS_POPUP,
            0,
            0,
            WIN_W as i32,
            WIN_H as i32,
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        windows::Win32::UI::Shell::DragAcceptFiles(hwnd, true);
        Some(hwnd)
    }
}
