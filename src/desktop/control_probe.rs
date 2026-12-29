//! Look up a control inside a known test-process HWND. Input is dispatched
//! directly to GPUI, never to the system or to another process.
use super::*;
use pinpix::geometry::Rect;
use windows::Win32::{
    Foundation::HWND,
    System::{Com::*, StationsAndDesktops::*, Threading::GetCurrentThreadId},
    UI::{Accessibility::*, WindowsAndMessaging::GetWindowThreadProcessId},
};

fn bounds(desk: usize, handle: usize, name: &str) -> windows::core::Result<Option<Rect>> {
    struct Sta;
    impl Drop for Sta {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        let desktop = HDESK(desk as _);
        SetThreadDesktop(desktop)?;
        let window = HWND(handle as _);
        let mut pid = 0;
        let thread = GetWindowThreadProcessId(window, Some(&mut pid));
        assert_eq!(pid, std::process::id());
        assert_eq!(GetThreadDesktop(thread)?, desktop);
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _guard = Sta;
        let automation: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        automation.SetConnectionTimeout(1500)?;
        automation.SetTransactionTimeout(1500)?;
        let root = automation.ElementFromHandle(window)?;
        let children = root.FindAll(TreeScope_Descendants, &automation.CreateTrueCondition()?)?;
        let mut matched = None;
        for n in 0..children.Length()? {
            let el = children.GetElement(n)?;
            if el.CurrentControlType()? == UIA_ButtonControlTypeId
                && el.CurrentName()?.to_string() == name
            {
                let r = Rect::from(el.CurrentBoundingRectangle()?);
                if !r.empty() {
                    assert!(matched.is_none(), "multiple buttons named {name}");
                    matched = Some(r);
                }
            }
        }
        Ok(matched)
    }
}

pub(super) async fn click(cx: &AsyncApp, h: AnyWindowHandle, caption: &str) {
    let (desktop, hwnd) = cx.update(|cx| {
        assert!(!state(cx).system_integration);
        h.update(cx, |_, w, _| {
            assert!(w.is_a11y_enabled());
            (
                unsafe { GetThreadDesktop(GetCurrentThreadId()).unwrap() }.0 as usize,
                win::hwnd(w).0 as usize,
            )
        })
        .unwrap()
    });
    for _ in 0..12 {
        // Establish the Windows adapter first, and allow GPUI to publish
        // the tree after the window gains an accessibility client.
        cx.update(|cx| {
            h.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
            .unwrap()
        });
        let (tx, rx) = async_channel::bounded(1);
        let name = caption.to_owned();
        std::thread::spawn(move || tx.send_blocking(bounds(desktop, hwnd, &name)).unwrap());
        if let Some(r) = rx.recv().await.unwrap().unwrap() {
            cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    let client = win::client(win::hwnd(w)).unwrap();
                    assert!(
                        client.contains(r.center()),
                        "{caption} in {r:?} outside {client:?}"
                    );
                    let p = r.center() - client.start();
                    probe::click(
                        w,
                        cx,
                        p.x as f32 / w.scale_factor(),
                        p.y as f32 / w.scale_factor(),
                    );
                })
                .unwrap()
            });
            return;
        }
        probe::tick(cx).await;
    }
    panic!("no control named {caption} in the test window")
}

type Reply = async_channel::Receiver<anyhow::Result<Option<PathBuf>>>;
struct Answer {
    extension: String,
    title: String,
    default: Option<String>,
    reply: Reply,
}
struct Picker(std::cell::RefCell<Option<Answer>>);
impl Global for Picker {}

pub(super) fn selection(cx: &App, request: pinpix::native::dialog::Dialog) -> Option<Reply> {
    assert!(!state(cx).system_integration);
    let expected = cx
        .try_global::<Picker>()?
        .0
        .borrow_mut()
        .take()
        .expect("unsolicited dialog");
    assert!(matches!(request.kind, pinpix::native::dialog::Kind::Save));
    assert_eq!(request.directory, state(cx).paths.captures());
    assert_eq!(request.extension, expected.extension);
    assert_eq!(request.title, expected.title);
    if let Some(name) = expected.default {
        assert_eq!(request.filename, name);
    } else {
        let name = format!(r"^PinPix_\d{{8}}_\d{{6}}\.{}$", request.extension);
        assert!(
            regex::Regex::new(&name)
                .unwrap()
                .is_match(&request.filename),
            "unexpected name {}",
            request.filename
        );
    }
    Some(expected.reply)
}

pub(super) async fn pick(
    cx: &AsyncApp,
    h: AnyWindowHandle,
    button: &str,
    title: &str,
    ext: &str,
    default: Option<String>,
    path: Option<&std::path::Path>,
) {
    let (tx, rx) = async_channel::bounded(1);
    cx.update(|cx| {
        assert!(!state(cx).system_integration);
        let s = state(cx);
        let root = std::env::current_dir().unwrap();
        assert_eq!(s.paths.root, root.join("PINPIX_DATA_DIR"));
        let output = s.paths.captures();
        std::fs::create_dir_all(&output).unwrap();
        if let Some(target) = path {
            assert_eq!(target.parent(), Some(output.as_path()));
            assert_eq!(target.extension().unwrap(), ext);
        }
        if !cx.has_global::<Picker>() {
            cx.set_global(Picker(std::cell::RefCell::new(None)));
        }
        let ticket = Answer {
            extension: ext.into(),
            title: t(cx, title),
            default,
            reply: rx,
        };
        assert!(
            cx.global::<Picker>()
                .0
                .borrow_mut()
                .replace(ticket)
                .is_none()
        );
    });
    click(cx, h, button).await;
    probe::until(cx, |cx| cx.global::<Picker>().0.borrow().is_none()).await;
    tx.send(Ok(path.map(ToOwned::to_owned))).await.unwrap();
}
