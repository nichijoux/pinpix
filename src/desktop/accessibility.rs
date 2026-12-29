//! Use the real Windows UI Automation client, scoped to one private GPUI
//! window owned by this test. Never walk the desktop or ask for field values.
use super::*;
use std::prelude::v1::test;
use windows::Win32::{
    Foundation::HWND,
    System::{Com::*, StationsAndDesktops::*, Threading::GetCurrentThreadId},
    UI::{Accessibility::*, WindowsAndMessaging::GetWindowThreadProcessId},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn buttons(desktop: usize, window: usize) -> windows::core::Result<Vec<(String, i32)>> {
    unsafe {
        SetThreadDesktop(HDESK(desktop as _))?;
        let mut pid = 0;
        let h = HWND(window as _);
        let tid = GetWindowThreadProcessId(h, Some(&mut pid));
        assert_eq!(pid, std::process::id());
        assert_eq!(GetThreadDesktop(tid)?.0 as usize, desktop);
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let _com = Apartment;
        let uia: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        uia.SetConnectionTimeout(1500)?;
        uia.SetTransactionTimeout(1500)?;
        let root = uia.ElementFromHandle(h)?;
        let cond = uia.CreateTrueCondition()?;
        let rows = root.FindAll(TreeScope_Descendants, &cond)?;
        (0..rows.Length()?)
            .map(|i| {
                let node = rows.GetElement(i)?;
                Ok((
                    node.CurrentName()?.to_string(),
                    node.CurrentControlType()?.0,
                ))
            })
            .collect()
    }
}

async fn verify(
    cx: &AsyncApp,
    h: AnyWindowHandle,
    name: &str,
    role: &str,
    kind: UIA_CONTROLTYPE_ID,
) {
    let (desktop, window) = cx.update(|cx| {
        h.update(cx, |_, w, _| {
            assert!(w.is_a11y_enabled());
            (
                unsafe { GetThreadDesktop(GetCurrentThreadId()).unwrap().0 as usize },
                win::hwnd(w).0 as usize,
            )
        })
        .unwrap()
    });
    let query = || {
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || {
            tx.send_blocking(buttons(desktop, window)).unwrap();
        });
        rx
    };
    // The first request activates the lazy AccessKit adapter.
    query().recv().await.unwrap().unwrap();
    let active = || cx.update(|cx| h.update(cx, |_, w, _| w.is_a11y_active()).unwrap());
    for _ in 0..400 {
        if active() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(15))
            .await;
    }
    assert!(
        active(),
        "Windows failed to activate the GPUI accessibility tree"
    );
    let json = cx.update(|cx| {
        h.update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json().unwrap()
        })
        .unwrap()
    });
    let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
    let nodes = tree["nodes"].as_object().unwrap();
    assert!(
        nodes.values().any(|item| {
            let aria = &item["aria"];
            aria["label"] == name && aria["role"] == role
        }),
        "missing GPUI {role} label {name}"
    );
    let result = query().recv().await.unwrap().unwrap();
    assert!(
        result.iter().any(|(n, r)| n == name && *r == kind.0),
        "missing Windows control {name}, received {result:?}"
    );
}

#[test]
fn bilingual_capture_and_edit_controls_reach_the_windows_adapter() {
    probe::run(async |cx| {
        cx.update(|cx| panel::show(cx, 0));
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let h = cx.update(|cx| state(cx).panel.unwrap());
        for language in [Language::Chinese, Language::English] {
            cx.update(|cx| {
                edit(cx).lang = language;
                kit::apply_theme(cx);
            });
            probe::tick(cx).await;
            verify(
                cx,
                h,
                &language.t("home.capture_rect"),
                "Button",
                UIA_ButtonControlTypeId,
            )
            .await;
        }
        cx.update(|cx| close(Some(h), cx));
        probe::until(cx, |cx| cx.windows().is_empty()).await;
        cx.update(recognition::generator);
        probe::until(cx, |cx| cx.windows().len() == 1).await;
        let h = cx.update(|cx| cx.windows()[0]);
        probe::tick(cx).await;
        verify(
            cx,
            h,
            &Language::English.t("barcode.qrcode"),
            "TextInput",
            UIA_EditControlTypeId,
        )
        .await;
    });
}
