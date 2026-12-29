use crate::geometry::{Pt, Rect};
use anyhow::{Result, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

pub fn reduce_motion() -> bool {
    let mut enabled = windows::core::BOOL::default();
    let readable = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    readable && !enabled.as_bool()
}

pub fn hwnd(window: &gpui::Window) -> HWND {
    let RawWindowHandle::Win32(win) = HasWindowHandle::window_handle(window)
        .expect("live GPUI window")
        .as_raw()
    else {
        unreachable!()
    };
    HWND(win.hwnd.get() as *mut _)
}
pub fn client(h: HWND) -> Result<Rect> {
    let mut r = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        GetClientRect(h, &mut r)?;
        ClientToScreen(h, &mut origin).ok()?;
    }
    Ok(Rect::from(r).shift(origin.into()))
}
pub fn outer(h: HWND) -> Result<Rect> {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(h, &mut r)?;
    }
    Ok(r.into())
}
pub fn foreground(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}
pub fn move_top(h: HWND, r: Rect) -> Result<()> {
    ensure!(!r.empty(), "empty window rectangle");
    unsafe {
        SetWindowPos(
            h,
            Some(HWND_TOPMOST),
            r.l,
            r.t,
            r.w(),
            r.h(),
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )?;
    }
    Ok(())
}
pub fn position(h: HWND, p: Pt) {
    unsafe {
        let _ = SetWindowPos(
            h,
            None,
            p.x,
            p.y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}
pub fn popup(h: HWND, r: Rect, interactive: bool, exclude: bool) -> Result<()> {
    unsafe {
        // GPUI creates a topmost tool window. Strip the remaining non-client
        // frame before placing it in physical pixels, independent of its DPI.
        let style = GetWindowLongW(h, GWL_STYLE) as u32;
        let mask = WS_CAPTION | WS_THICKFRAME | WS_BORDER | WS_DLGFRAME;
        SetWindowLongW(h, GWL_STYLE, ((style & !mask.0) | WS_POPUP.0) as i32);
        if !interactive {
            let style = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            SetWindowLongW(h, GWL_EXSTYLE, (style | WS_EX_NOACTIVATE.0) as i32);
        }
        if exclude && SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE).is_err() {
            log::warn!("capture exclusion unavailable")
        }
        SetWindowPos(
            h,
            Some(HWND_TOPMOST),
            r.l,
            r.t,
            r.w(),
            r.h(),
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOOWNERZORDER,
        )?;
        // Mixed DPI transitions can change the frame on the first WM_DPICHANGED.
        let actual = client(h)?;
        if actual != r {
            let bounds = outer(h)?;
            let adjusted = Rect::xywh(
                bounds.l + r.l - actual.l,
                bounds.t + r.t - actual.t,
                bounds.w() + r.w() - actual.w(),
                bounds.h() + r.h() - actual.h(),
            );
            move_top(h, adjusted)?;
        }
    }
    Ok(())
}
/// Let the desktop compositor draw the original frameless pin's shadow
/// outside the screenshot. Keep the entire client area available for pixels.
pub fn pin_shadow(h: HWND) -> Result<()> {
    use windows::Win32::{Graphics::Dwm::*, UI::Controls::MARGINS};
    unsafe {
        let policy = DWMNCRP_ENABLED;
        DwmSetWindowAttribute(
            h,
            DWMWA_NCRENDERING_POLICY,
            std::ptr::from_ref(&policy).cast(),
            size_of_val(&policy) as u32,
        )?;
        // Rounded DWM shadows are optional on versions before Windows 11.
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            std::ptr::from_ref(&corner).cast(),
            size_of_val(&corner) as u32,
        );
        DwmExtendFrameIntoClientArea(
            h,
            &MARGINS {
                cyTopHeight: 1,
                ..Default::default()
            },
        )?;
    }
    Ok(())
}
pub fn opacity(h: HWND, alpha: u8, passthrough: bool) -> Result<()> {
    unsafe {
        let mut ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        ex &= !(WS_EX_TRANSPARENT | WS_EX_LAYERED).0;
        if passthrough {
            ex |= WS_EX_TRANSPARENT.0;
        }
        if passthrough || alpha < 255 {
            ex |= WS_EX_LAYERED.0;
        }
        SetWindowLongW(h, GWL_EXSTYLE, ex as i32);
        if ex & WS_EX_LAYERED.0 != 0 {
            SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA)?;
        }
    }
    Ok(())
}
pub fn trim() {
    use windows::Win32::System::{
        Memory::{HeapOptimizeResources, HeapSetInformation},
        SystemServices::{
            HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
        },
        Threading::{GetCurrentProcess, SetProcessWorkingSetSize},
    };
    let options = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    unsafe {
        // Release unused heap caches before trimming residency. NULL applies
        // to this process only. Unsupported heaps may decline the request.
        let _ = HeapSetInformation(
            None,
            HeapOptimizeResources,
            Some(std::ptr::from_ref(&options).cast()),
            std::mem::size_of_val(&options),
        );
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// GPUI's default Windows PlatformWindow has no start_window_move override.
/// Post to the window pump to avoid running DefWindowProc's modal drag loop
/// inside an event callback that still borrows the GPUI app.
/// Send the move command directly. GPUI counts WM_NCLBUTTONDOWN as another
/// click, which can turn the first few pixels of a drag into a double-click.
pub fn drag(h: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    let p = super::capture::cursor();
    let packed = (p.x as u16 as u32) | ((p.y as u16 as u32) << 16);
    unsafe {
        let _ = ReleaseCapture();
        let _ = PostMessageW(
            Some(h),
            WM_SYSCOMMAND,
            WPARAM((SC_MOVE | HTCAPTION) as usize),
            LPARAM(packed as isize),
        );
    }
}
