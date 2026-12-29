//! An actual HWND in a private, non-input desktop. Its own WM_PRINTCLIENT
//! handler paints a known viewport into a memory DC. No global input or
//! display pixels are consulted.
use super::*;
use crate::{
    geometry::pt,
    native::input,
    scroll::{Command, Event, Runner, Source},
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LRESULT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW, StationsAndDesktops::*, Threading::GetCurrentThreadId,
        },
    },
    core::{HSTRING, PCWSTR, w},
};
const CLASS: PCWSTR = w!("PinPixLocalScrollTarget");

fn pattern(x: u32, y: u32) -> image::Rgba<u8> {
    image::Rgba([x as u8, (y * 3) as u8, (x * y) as u8, 255])
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let ticks = (wp.0 >> 16) as i16;
                let offset = GetWindowLongPtrW(h, GWLP_USERDATA);
                SetWindowLongPtrW(
                    h,
                    GWLP_USERDATA,
                    (offset - (ticks as isize / 120) * 20).clamp(0, 180),
                );
                LRESULT(0)
            }
            WM_PRINTCLIENT => {
                let offset = GetWindowLongPtrW(h, GWLP_USERDATA) as u32;
                let bitmap = RgbaImage::from_fn(200, 160, |x, y| {
                    let [r, g, b, a] = pattern(x, y + offset).0;
                    image::Rgba([b, g, r, a])
                });
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as _,
                        biWidth: 200,
                        biHeight: -160,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let lines = StretchDIBits(
                    HDC(wp.0 as _),
                    0,
                    0,
                    200,
                    160,
                    0,
                    0,
                    200,
                    160,
                    Some(bitmap.as_ptr().cast()),
                    &info,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                LRESULT(lines as isize)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}
struct Desk {
    old: HDESK,
    desk: HDESK,
}
impl Drop for Desk {
    fn drop(&mut self) {
        unsafe {
            SetThreadDesktop(self.old).unwrap();
            CloseDesktop(self.desk).unwrap();
        }
    }
}
struct Target {
    h: HWND,
    instance: HINSTANCE,
}
impl Drop for Target {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h).unwrap();
            UnregisterClassW(CLASS, Some(self.instance)).unwrap()
        }
    }
}
struct Page {
    target: Target,
    source: Grabber,
    dest: Grabber,
    dispatch: Arc<Mutex<Vec<bool>>>,
    _desktop: Desk,
}
impl Page {
    fn open(dispatch: Arc<Mutex<Vec<bool>>>) -> Result<Self> {
        unsafe {
            let old = GetThreadDesktop(GetCurrentThreadId())?;
            let desk = CreateDesktopW(
                &HSTRING::from(format!("PinPix-Scroll-{}", std::process::id())),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                0x1ff,
                None,
            )?;
            SetThreadDesktop(desk)?;
            let desktop = Desk { old, desk };
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: CLASS,
                lpfnWndProc: Some(proc),
                ..Default::default()
            };
            ensure!(RegisterClassW(&class) != 0, "register scroll target");
            let target = Target {
                h: CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    CLASS,
                    w!("test"),
                    WS_POPUP | WS_VISIBLE,
                    50,
                    50,
                    200,
                    160,
                    None,
                    None,
                    Some(instance),
                    None,
                )?,
                instance,
            };
            let r = Rect::xywh(0, 0, 200, 160);
            Ok(Self {
                target,
                source: Grabber::new(r)?,
                dest: Grabber::new(r)?,
                dispatch,
                _desktop: desktop,
            })
        }
    }
}
impl Source for Page {
    fn read(&mut self, out: &mut RgbaImage) -> Result<()> {
        unsafe {
            let h = self.target.h;
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(h), WM_MOUSEWHEEL, WM_MOUSEHWHEEL, PM_REMOVE)
                .as_bool()
            {
                assert_eq!(msg.hwnd, h);
                assert_eq!((msg.wParam.0 >> 16) as i16, -360);
                assert_eq!(msg.lParam.0 as i16, 150);
                assert_eq!((msg.lParam.0 >> 16) as i16, 130);
                DispatchMessageW(&msg);
            }
            assert_eq!(
                SendMessageW(
                    h,
                    WM_PRINTCLIENT,
                    Some(WPARAM(self.source.memory.0 as _)),
                    None
                )
                .0,
                160
            );
        }
        self.dest.read_dc(self.source.memory, pt(0, 0), out)
    }
    fn scroll(&mut self, horizontal: bool, simulate: bool) {
        self.dispatch.lock().unwrap().push(simulate);
        // Even on the fallback branch address only our synthetic window.
        assert!(input::post_wheel(self.target.h, pt(150, 130), horizontal))
    }
}
#[test]
fn hwnd_scroll_and_stall_fallback() {
    let calls = Arc::new(Mutex::new(vec![]));
    let log = calls.clone();
    let (runner, events) = Runner::start(true, move || Page::open(log)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let take = || loop {
        assert!(Instant::now() < deadline, "worker stalled");
        match events.try_recv() {
            Ok(e) => break e,
            Err(async_channel::TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(4)),
            _ => panic!("target worker disconnected"),
        }
    };
    let Event::Update(first) = take() else {
        panic!("could not open scroll target")
    };
    assert_eq!(first.size, (200, 160));
    runner.send(Command::Auto);
    loop {
        let Event::Update(s) = take() else {
            panic!("lost worker")
        };
        if !s.auto {
            assert_eq!(s.size, (200, 340));
            break;
        }
    }
    let calls = calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 14);
    assert_eq!(&calls[..5], &[false; 5]);
    assert!(calls[5..].iter().all(|s| *s));
    runner.send(Command::Pin);
    let Event::Finished {
        pin: true,
        image: Some(got),
    } = take()
    else {
        panic!("missing result")
    };
    assert_eq!(got, RgbaImage::from_fn(200, 340, pattern));
    drop(runner);
    assert!(events.is_closed());
}
