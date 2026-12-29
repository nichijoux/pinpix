//! A real Win32 control, private desktop, WM_*WHEEL and WM_PRINTCLIENT.
//! The source DC always belongs to this test. No system input is generated.
use super::*;
use crate::{
    geometry::pt,
    native::input,
    scroll::{Command, Event, Events, Runner, Source, Status},
    stitch::Direction,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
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

const W: i32 = 200;
const H: i32 = 160;

#[derive(Default)]
struct Metrics {
    received: AtomicUsize,
    fallback: AtomicUsize,
    backward: AtomicBool,
    released: AtomicBool,
}
struct Page {
    surface: Grabber,
    x: i32,
    y: i32,
    metrics: Arc<Metrics>,
}
thread_local! { static PAGE: std::cell::RefCell<Option<Page>> = const { std::cell::RefCell::new(None) }; }
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let result = PAGE
            .try_with(|slot| {
                let mut borrow = slot.try_borrow_mut().ok()?;
                let page = borrow.as_mut()?;
                match msg {
                    WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                        let raw = (w.0 >> 16) as i16;
                        let offset = if msg == WM_MOUSEWHEEL {
                            &mut page.y
                        } else {
                            &mut page.x
                        };
                        *offset = (*offset - i32::from(raw) / 6).clamp(0, 120);
                        page.metrics.received.fetch_add(1, SeqCst);
                        Some(LRESULT(0))
                    }
                    WM_PRINTCLIENT => {
                        let ok = BitBlt(
                            HDC(w.0 as _),
                            0,
                            0,
                            W,
                            H,
                            Some(page.surface.memory),
                            page.x,
                            page.y,
                            SRCCOPY,
                        )
                        .is_ok();
                        Some(LRESULT(if ok { 1 } else { 0 }))
                    }
                    _ => None,
                }
            })
            .ok()
            .flatten();
        result.unwrap_or_else(|| DefWindowProcW(h, msg, w, l))
    }
}

// Same page as the 1660413 long capture fixture. Keep the high-entropy
// variant separate: the coarse horizontal matcher makes a different
// decision at a 30 px displacement, even on the reference build.
fn pixel(x: u32, y: u32) -> [u8; 4] {
    [x as u8, (y * 3) as u8, (x * y) as u8, 255]
}
fn noise(x: u32, y: u32) -> [u8; 4] {
    let mut n = (y * 400 + x).wrapping_mul(0x3aa31429);
    n = (n ^ (n >> 13)).wrapping_mul(0x79d6c325);
    [n as u8, (n >> 8) as u8, (n >> 21) as u8, 255]
}
struct PrivateDesktop(HDESK, HDESK);
impl Drop for PrivateDesktop {
    fn drop(&mut self) {
        unsafe {
            SetThreadDesktop(self.1).unwrap();
            CloseDesktop(self.0).unwrap();
        }
    }
}
struct Viewport {
    h: HWND,
    instance: HINSTANCE,
    class_name: HSTRING,
    metrics: Arc<Metrics>,
    visible: Grabber,
    readback: Grabber,
    horizontal: bool,
    _desktop: PrivateDesktop,
}
impl Viewport {
    fn create(metrics: Arc<Metrics>, horizontal: bool) -> Result<Self> {
        Self::render(metrics, horizontal, pixel)
    }
    fn render(
        metrics: Arc<Metrics>,
        horizontal: bool,
        pattern: fn(u32, u32) -> [u8; 4],
    ) -> Result<Self> {
        let tid = unsafe { GetCurrentThreadId() };
        let previous = unsafe { GetThreadDesktop(tid)? };
        let desktop = unsafe {
            let desk = CreateDesktopW(
                &HSTRING::from(format!("Scroll-{}-{tid}", std::process::id())),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                0x01ff,
                None,
            )?;
            SetThreadDesktop(desk)?;
            desk
        };
        let _desktop = PrivateDesktop(desktop, previous);
        let page_size = Rect::xywh(0, 0, W + 120, H + 120);
        let page = Page {
            surface: Grabber::new(page_size)?,
            x: 0,
            y: 0,
            metrics: metrics.clone(),
        };
        let viewport = Rect::xywh(0, 0, W, H);
        let visible = Grabber::new(viewport)?;
        let readback = Grabber::new(viewport)?;
        unsafe {
            let bytes =
                std::slice::from_raw_parts_mut(page.surface.bits, page_size.area() as usize * 4);
            for (i, p) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let [r, g, b, a] = pattern(
                    i as u32 % page_size.w() as u32,
                    i as u32 / page_size.w() as u32,
                );
                *p = [b, g, r, a];
            }
            let instance = GetModuleHandleW(None)?.into();
            let class_name = HSTRING::from(format!("PinPix.Test.ScrollView.{tid}"));
            let class = WNDCLASSW {
                lpszClassName: PCWSTR(class_name.as_ptr()),
                lpfnWndProc: Some(proc),
                hInstance: instance,
                ..Default::default()
            };
            ensure!(RegisterClassW(&class) != 0, "private control class");
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                &class_name,
                w!("Scroll fixture"),
                WS_POPUP,
                0,
                0,
                W,
                H,
                None,
                None,
                Some(instance),
                None,
            )?;
            PAGE.with(|slot| assert!(slot.replace(Some(page)).is_none()));
            Ok(Self {
                h,
                instance,
                class_name,
                _desktop,
                metrics,
                visible,
                readback,
                horizontal,
            })
        }
    }
}

impl Source for Viewport {
    fn read(&mut self, out: &mut RgbaImage) -> Result<()> {
        unsafe {
            if self.metrics.backward.swap(false, SeqCst) {
                let message = if self.horizontal {
                    WM_MOUSEHWHEEL
                } else {
                    WM_MOUSEWHEEL
                };
                PostMessageW(Some(self.h), message, WPARAM(180 << 16), LPARAM(0))?;
            }
            let mut msg = MSG::default();
            while PeekMessageW(
                &mut msg,
                Some(self.h),
                WM_MOUSEWHEEL,
                WM_MOUSEHWHEEL,
                PM_REMOVE,
            )
            .as_bool()
            {
                assert_eq!(msg.hwnd, self.h);
                assert_eq!(
                    msg.message,
                    if self.horizontal {
                        WM_MOUSEHWHEEL
                    } else {
                        WM_MOUSEWHEEL
                    }
                );
                if (msg.wParam.0 >> 16) as i16 == -360 {
                    assert_eq!(msg.lParam.0 as i16, -193);
                    assert_eq!((msg.lParam.0 >> 16) as i16, -145);
                } else {
                    assert_eq!((msg.wParam.0 >> 16) as i16, 180)
                }
                DispatchMessageW(&msg);
            }
            let done = SendMessageW(
                self.h,
                WM_PRINTCLIENT,
                Some(WPARAM(self.visible.memory.0 as usize)),
                None,
            );
            ensure!(done.0 == 1, "private render failed");
        }
        self.readback.read_dc(self.visible.memory, pt(0, 0), out)
    }
    fn scroll(&mut self, horizontal: bool, simulate: bool) {
        assert_eq!(self.horizontal, horizontal);
        if simulate {
            self.metrics.fallback.fetch_add(1, SeqCst);
        }
        // Never call SendInput. Also route fallback ticks to the private control.
        assert!(input::post_wheel(self.h, pt(-193, -145), horizontal));
    }
}
impl Drop for Viewport {
    fn drop(&mut self) {
        unsafe {
            PAGE.with(|slot| slot.take());
            DestroyWindow(self.h).unwrap();
            UnregisterClassW(&self.class_name, Some(self.instance)).unwrap();
        }
        self.metrics.released.store(true, SeqCst)
    }
}
fn next(events: &Events) -> Event {
    let start = Instant::now();
    loop {
        if let Ok(e) = events.try_recv() {
            return e;
        }
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "no scrolling update"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn status(events: &Events) -> Status {
    match next(events) {
        Event::Update(s) => s,
        Event::Failed(e) => panic!("{e}"),
        _ => panic!("unexpected completion"),
    }
}
#[test]
fn scroll_both_axes_on_one_dib_and_reverse_after_stall() {
    for horizontal in [false, true] {
        let m = Arc::new(Metrics::default());
        let worker = m.clone();
        let (run, events) =
            Runner::start(true, move || Viewport::create(worker, horizontal)).unwrap();
        let size = |n: usize| {
            if horizontal {
                (200 + n, 160)
            } else {
                (200, 160 + n)
            }
        };
        assert_eq!(status(&events).size, size(0));
        if horizontal {
            run.send(Command::Axis);
            assert_eq!(status(&events).direction, Direction::Horizontal);
            assert_eq!(status(&events).size, size(0));
        }
        run.send(Command::Auto);
        assert!(status(&events).auto);
        for n in [60, 120] {
            let s = status(&events);
            assert!(s.auto && s.preview.is_some());
            assert_eq!(s.size, size(n));
        }
        let stalled = status(&events);
        assert!(!stalled.auto);
        assert_eq!(stalled.size, size(120));
        assert_eq!(m.received.load(SeqCst), 13);
        assert_eq!(m.fallback.load(SeqCst), 9);
        m.backward.store(true, SeqCst);
        let back = status(&events);
        assert_eq!(back.size, size(90));
        assert_eq!(m.received.load(SeqCst), 14);
        run.send(if horizontal {
            Command::Pin
        } else {
            Command::Copy
        });
        let Event::Finished {
            pin,
            image: Some(page),
        } = next(&events)
        else {
            panic!("missing image")
        };
        drop(run);
        assert_eq!(pin, horizontal);
        assert!(m.released.load(SeqCst));
        let (width, height) = size(90);
        assert_eq!(page.dimensions(), (width as u32, height as u32));
        for (x, y, p) in page.enumerate_pixels() {
            assert_eq!(p.0, pixel(x, y), "changed pixel {x},{y}");
        }
    }
}

// On the original high-frequency sample the Go oracle leaves the horizontal
// canvas intact after -30, but trims the vertical canvas to 250 px. Verify
// delivery (including all 14 messages) independently of the stall callback.
#[test]
fn noise_reverse_at_thirty_matches_both_reference_decisions() {
    for horizontal in [false, true] {
        let m = Arc::new(Metrics::default());
        let worker = m.clone();
        let (run, events) =
            Runner::start(true, move || Viewport::render(worker, horizontal, noise)).unwrap();
        assert_eq!(status(&events).size, (200, 160));
        if horizontal {
            run.send(Command::Axis);
            assert_eq!(status(&events).direction, Direction::Horizontal);
            assert_eq!(status(&events).size, (200, 160));
        }
        run.send(Command::Auto);
        assert!(status(&events).auto);
        for n in [60, 120] {
            let s = status(&events);
            assert!(s.auto && s.preview.is_some());
            assert_eq!(
                s.size,
                if horizontal {
                    (200 + n, 160)
                } else {
                    (200, 160 + n)
                }
            );
        }
        let s = status(&events);
        assert!(!s.auto && s.crop);
        assert_eq!(s.size, if horizontal { (320, 160) } else { (200, 280) });
        assert_eq!(m.received.load(SeqCst), 13);
        assert_eq!(m.fallback.load(SeqCst), 9);
        m.backward.store(true, SeqCst);
        let start = Instant::now();
        while m.received.load(SeqCst) != 14 {
            assert!(start.elapsed() < Duration::from_secs(6));
            std::thread::sleep(Duration::from_millis(2));
        }
        if !horizontal {
            let cropped = status(&events);
            assert!(cropped.crop);
            assert_eq!(cropped.size, (200, 250));
        }
        // An unchanged frame doesn't post a status. The following command
        // runs only after the worker has consumed the backward scroll frame.
        run.send(Command::ReverseCrop);
        let after = status(&events);
        assert!(!after.crop && !after.auto);
        let size = if horizontal {
            (320usize, 160usize)
        } else {
            (200, 250)
        };
        assert_eq!(after.size, size);
        run.send(Command::Copy);
        let Event::Finished {
            pin: false,
            image: Some(final_image),
        } = next(&events)
        else {
            panic!("no final image")
        };
        drop(run);
        assert!(m.released.load(SeqCst));
        assert_eq!(final_image.dimensions(), (size.0 as u32, size.1 as u32));
        for (x, y, p) in final_image.enumerate_pixels() {
            assert_eq!(p.0, noise(x, y), "image mismatch at {x},{y}");
        }
    }
}
