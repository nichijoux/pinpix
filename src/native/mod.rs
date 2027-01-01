//! Thin, thread-affine Win32 adapters. Raw window handles are never moved to
//! worker threads. Window events reenter the app only via the command queue.
pub mod autorun;
pub mod capture;
pub mod clipboard;
pub mod dialog;
pub mod drag;
pub mod hdr;
pub mod host;
pub mod input;
pub mod snapshot;
pub mod window;

use crate::geometry::{Pt, Rect, pt, rect};
use windows::Win32::{
    Foundation::{POINT, RECT},
    System::Com::{COINIT, CoInitializeEx, CoUninitialize},
};

/// Successful COM initialization, including S_FALSE, must be balanced once
/// on this thread. Keep the guard until after the last interface is dropped.
pub fn apartment(mode: COINIT) -> windows::core::Result<impl Drop> {
    struct Guard(std::marker::PhantomData<*mut ()>);
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe { CoInitializeEx(None, mode).ok()? };
    Ok(Guard(std::marker::PhantomData))
}

impl From<POINT> for Pt {
    fn from(p: POINT) -> Self {
        pt(p.x, p.y)
    }
}
impl From<Pt> for POINT {
    fn from(p: Pt) -> Self {
        Self { x: p.x, y: p.y }
    }
}
impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        rect(r.left, r.top, r.right, r.bottom)
    }
}
impl From<Rect> for RECT {
    fn from(r: Rect) -> Self {
        Self {
            left: r.l,
            top: r.t,
            right: r.r,
            bottom: r.b,
        }
    }
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn from_wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|v| *v == 0).unwrap_or(s.len())])
}
