use crate::geometry::{Pt, Rect};
use anyhow::{Result, ensure};
use image::RgbaImage;
use std::ptr;
use windows::{
    Win32::{
        Foundation::{LPARAM, POINT, RECT},
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Owned},
};

#[derive(Debug, Clone)]
pub struct Monitor {
    pub id: usize,
    pub name: String,
    pub bounds: Rect,
    pub work: Rect,
    pub primary: bool,
    pub scale: f32,
}
pub fn cursor() -> Pt {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p.into()
}
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn enumerate(
        handle: HMONITOR,
        _: HDC,
        _: *mut RECT,
        param: LPARAM,
    ) -> BOOL {
        // EnumDisplayMonitors calls back synchronously on this thread.
        let list = unsafe { &mut *(param.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(handle, &mut info.monitorInfo) }.as_bool() {
            let (mut x, mut y) = (96, 96);
            if unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.is_err()
                || x == 0
            {
                x = 96;
            }
            let base = info.monitorInfo;
            list.push(Monitor {
                id: handle.0 as usize,
                name: super::from_wide(&info.szDevice),
                bounds: base.rcMonitor.into(),
                work: base.rcWork.into(),
                scale: x as f32 / 96.,
                primary: base.dwFlags & 1 != 0,
            })
        }
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enumerate),
            LPARAM(ptr::from_mut(&mut list) as isize),
        );
    }
    list
}
pub fn at(p: Pt) -> Option<Monitor> {
    let mut monitors = monitors();
    let i = monitors
        .iter()
        .position(|m| m.bounds.contains(p))
        .or_else(|| monitors.iter().position(|m| m.primary))?;
    Some(monitors.swap_remove(i))
}
pub fn virtual_desktop() -> Rect {
    unsafe {
        Rect::xywh(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}
pub fn primary() -> Result<RgbaImage> {
    primary_from(&monitors(), capture_monitor, || {
        Grabber::new(virtual_desktop())?.frame()
    })
}
fn primary_from(
    displays: &[Monitor],
    grab: impl FnOnce(&Monitor) -> Result<RgbaImage>,
    desktop: impl FnOnce() -> Result<RgbaImage>,
) -> Result<RgbaImage> {
    if let Some(m) = displays.iter().find(|m| m.primary) {
        // A failed primary capture must not silently include other displays.
        return grab(m);
    }
    desktop()
}
#[cfg(test)]
mod primary_contract;
pub fn capture_monitor(m: &Monitor) -> Result<RgbaImage> {
    capture_at_white(m, super::hdr::white_level(&m.name))
}
fn capture_at_white(m: &Monitor, white: Option<f64>) -> Result<RgbaImage> {
    if let Some(image) = white.and_then(|nits| super::hdr::frame(m, nits)) {
        return Ok(image);
    }
    Grabber::new(m.bounds)?.frame()
}

/// Query the active display paths once. Limit concurrent readbacks to two
/// and keep the DC, DXGI duplication and D3D context local to each thread.
pub fn freeze<T: Send>(
    mut displays: Vec<Monitor>,
    prepare: fn(Monitor, RgbaImage) -> T,
) -> Result<Vec<T>> {
    ensure!(!displays.is_empty(), "no displays");
    if displays.len() == 1 {
        let m = displays.pop().unwrap();
        let pixels = capture_monitor(&m)?;
        return Ok(vec![prepare(m, pixels)]);
    }
    let levels = super::hdr::white_levels(&displays);
    let split = displays.len().div_ceil(2);
    let right = displays.split_off(split);
    let grab = |group: Vec<Monitor>, levels: &[Option<f64>]| {
        group
            .into_iter()
            .zip(levels)
            .map(|(m, &white)| {
                let pixels = capture_at_white(&m, white)?;
                Ok(prepare(m, pixels))
            })
            .collect::<Result<Vec<_>>>()
    };
    std::thread::scope(|scope| {
        let other = std::thread::Builder::new()
            .name("pinpix-display".into())
            .spawn_scoped(scope, || grab(right, &levels[split..]))?;
        let first = grab(displays, &levels[..split]);
        let rest = other
            .join()
            .map_err(|_| anyhow::anyhow!("display capture thread failed"))?;
        let mut frames = first?;
        frames.extend(rest?);
        Ok(frames)
    })
}

/// Reuses a top-down BGRA DIB, with the source and memory DC on one thread.
pub struct Grabber {
    bounds: Rect,
    screen: HDC,
    memory: HDC,
    bitmap: Owned<HBITMAP>,
    old: HGDIOBJ,
    bits: *mut u8,
}
impl Grabber {
    pub fn new(bounds: Rect) -> Result<Self> {
        ensure!(!bounds.empty(), "empty capture region");
        ensure!(
            bounds.area() <= (isize::MAX / 4) as i64,
            "capture region too large"
        );
        let mut s = Self {
            bounds,
            screen: unsafe { GetDC(None) },
            memory: HDC::default(),
            bitmap: Owned::default(),
            old: HGDIOBJ::default(),
            bits: ptr::null_mut(),
        };
        ensure!(!s.screen.is_invalid(), "GetDC");
        s.memory = unsafe { CreateCompatibleDC(Some(s.screen)) };
        ensure!(!s.memory.is_invalid(), "CreateCompatibleDC");
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bounds.w(),
                biHeight: -bounds.h(),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw = ptr::null_mut();
        let bitmap =
            unsafe { CreateDIBSection(Some(s.screen), &info, DIB_RGB_COLORS, &mut raw, None, 0) }?;
        s.bitmap = unsafe { Owned::new(bitmap) };
        ensure!(!raw.is_null(), "CreateDIBSection");
        s.bits = raw.cast();
        s.old = unsafe { SelectObject(s.memory, bitmap.into()) };
        ensure!(!s.old.is_invalid(), "SelectObject");
        Ok(s)
    }
    pub fn frame(&mut self) -> Result<RgbaImage> {
        let mut image = RgbaImage::new(0, 0);
        self.read(&mut image)?;
        Ok(image)
    }
    pub fn read(&mut self, out: &mut RgbaImage) -> Result<()> {
        self.read_dc(self.screen, self.bounds.start(), out)
    }
    fn read_dc(&mut self, src: HDC, pos: Pt, out: &mut RgbaImage) -> Result<()> {
        let (w, h) = (self.bounds.w(), self.bounds.h());
        let len = w as usize * h as usize * 4;
        if out.dimensions() != (w as u32, h as u32) || out.len() != len {
            *out = RgbaImage::new(w as u32, h as u32)
        }
        unsafe {
            BitBlt(
                self.memory,
                0,
                0,
                w,
                h,
                Some(src),
                pos.x,
                pos.y,
                SRCCOPY | CAPTUREBLT,
            )?;
            GdiFlush().ok()?;
            // This DIB is 32-bpp, top down, with no extra row padding.
            // Its mapping length is independent of the caller's buffer.
            let bytes = std::slice::from_raw_parts(self.bits, len);
            crate::canvas::swap_red_blue(bytes, out, true);
        }
        Ok(())
    }
}
impl Drop for Grabber {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_invalid() {
                let _ = SelectObject(self.memory, self.old);
            }
            if !self.memory.is_invalid() {
                let _ = DeleteDC(self.memory);
            }
            if !self.screen.is_invalid() {
                ReleaseDC(None, self.screen);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::pt;
    use windows::Win32::Foundation::COLORREF;
    #[test]
    fn gdi_copy_memory_dc_and_reuse() {
        let r = Rect::xywh(-300, -201, 11, 7);
        let source = Grabber::new(r).unwrap();
        let mut dest = Grabber::new(r).unwrap();
        let mut image = RgbaImage::new(0, 0);
        dest.read_dc(source.memory, pt(0, 0), &mut image).unwrap();
        assert_eq!(image.dimensions(), (11, 7));
        let mut image = RgbaImage::from_raw(11, 7, vec![0; 11 * 7 * 4 + 2048]).unwrap();
        let mut address = ptr::null();
        for i in 0..50 {
            unsafe {
                SetPixel(source.memory, 10, 6, COLORREF(0xDD3300 + i));
            }
            dest.read_dc(source.memory, pt(0, 0), &mut image).unwrap();
            assert_eq!(image.len(), 11 * 7 * 4);
            assert_eq!(image.get_pixel(10, 6).0, [i as u8, 0x33, 0xDD, 255]);
            if i != 0 {
                assert_eq!(address, image.as_ptr());
            }
            address = image.as_ptr();
        }
        assert!(Grabber::new(Rect::default()).is_err());
    }
}

#[cfg(test)]
mod scroll_fixture;

#[cfg(test)]
mod scroll_axes;

#[cfg(all(test, feature = "long-record-test"))]
mod long_record;

#[cfg(all(test, feature = "performance-test"))]
mod timing;
