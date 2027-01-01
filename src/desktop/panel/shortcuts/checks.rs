use super::*;
use std::prelude::v1::test;

#[test]
fn occupied_slot_does_not_steal_or_persist_a_binding() {
    let mut keys = Hotkeys::default();
    let mut attempts = vec![];
    assert!(!try_binding(&mut keys, 0, "Control+Shift+G", |set| {
        attempts.push(set.capture.clone());
        vec![]
    }));
    assert_eq!(attempts, ["Ctrl+1"]);
    attempts.clear();
    assert!(!try_binding(&mut keys, 0, "Alt+Z", |set| {
        attempts.push(set.capture.clone());
        vec![0]
    }));
    assert_eq!(attempts, ["Alt+Z", "Ctrl+1"]);
    assert_eq!(keys.capture, "Ctrl+1");
    assert!(try_binding(&mut keys, 0, "F11", |_| vec![1]));
    assert_eq!(keys.capture, "F11");
}

#[test]
fn canonical_chords_round_trip_to_windows() {
    let ctrl = Modifiers {
        control: true,
        ..Default::default()
    };
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let win = Modifiers {
        platform: true,
        ..Default::default()
    };
    let all = Modifiers {
        alt: true,
        shift: true,
        platform: true,
        ..ctrl
    };
    for (symbol, mods, chord, vk) in [
        ("z", all, "Ctrl+Alt+Shift+Super+Z", 90),
        ("f1", Modifiers::default(), "F1", 112),
        ("f12", Modifiers::default(), "F12", 123),
        ("f5", alt, "Alt+F5", 116),
        ("0", ctrl, "Ctrl+0", 48),
        ("9", win, "Super+9", 57),
        ("space", ctrl, "Ctrl+Space", 32),
        ("pagedown", alt, "Alt+PageDown", 34),
        ("left", shift, "Shift+Left", 37),
        ("]", ctrl, "Ctrl+]", 221),
        ("\\", alt, "Alt+\\", 220),
        ("-", ctrl, "Ctrl+-", 189),
    ] {
        assert_eq!(key(symbol, mods), Edit::Bind(chord.to_owned()));
        assert_eq!(pinpix::native::host::accelerator(chord).unwrap().1, vk);
    }
}

#[test]
fn cancel_preview_release_clear_and_rebind_restore_pin() {
    probe::run(async |cx| {
        cx.update(|cx| {
            edit(cx).settings.language = "en".into();
            edit(cx).lang = Language::resolve("en");
            show(cx, 2)
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        probe::tick(cx).await;
        let (h, panel, path) = cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            (h, probe::root::<Panel>(h, cx), state(cx).paths.settings())
        });
        let start = |cx: &AsyncApp| {
            cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    assert!(panel.read(cx).recorder.is_none());
                    probe::click(w, cx, 719., 210.);
                    assert_eq!(panel.read(cx).recorder.as_ref().unwrap().index, 2);
                })
                .unwrap()
            })
        };
        let send = |cx: &AsyncApp, k: &'static str| {
            cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    w.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx);
                })
                .unwrap()
            })
        };
        let check = |cx: &AsyncApp, hint: &str, invalid: bool| {
            cx.update(|cx| {
                let rec = panel.read(cx).recorder.as_ref().unwrap();
                assert_eq!(rec.hint, hint);
                assert_eq!(rec.invalid, invalid);
            })
        };
        let persisted = |cx: &AsyncApp, expected: &str| {
            cx.update(|cx| {
                assert!(panel.read(cx).recorder.is_none());
                assert_eq!(state(cx).settings.hotkeys.restore_pin, expected);
                let loaded = Settings::load(&path, state(cx).paths.captures(), None);
                assert_eq!(loaded.hotkeys.restore_pin, expected);
            })
        };
        send(cx, "f1");
        start(cx);
        send(cx, "z");
        check(cx, "Use Ctrl / Alt / Shift or F1–F12", true);
        send(cx, "ctrl-alt-unknown");
        check(cx, "Ctrl + Alt + …", false);
        cx.update(|cx| {
            h.update(cx, |_, w, cx| {
                w.dispatch_event(
                    PlatformInput::KeyUp(KeyUpEvent {
                        keystroke: Keystroke::parse("unknown").unwrap(),
                    }),
                    cx,
                );
            })
            .unwrap()
        });
        check(cx, "", false);
        send(cx, "ctrl-delete");
        check(cx, "Ctrl + …", false);
        send(cx, "ctrl-escape");
        assert!(!path.exists());
        assert_eq!(
            cx.update(|cx| state(cx).settings.hotkeys.restore_pin.clone()),
            "Ctrl+3"
        );
        start(cx);
        send(cx, "ctrl-1");
        persisted(cx, "Ctrl+3");
        assert!(!path.exists());
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        cx.update(|cx| assert!(toast::contents(cx).0.contains("unavailable")));
        for clear in ["delete", "backspace"] {
            start(cx);
            send(cx, "f12");
            send(cx, "f2");
            persisted(cx, "F12");
            start(cx);
            send(cx, clear);
            persisted(cx, "");
        }
        start(cx);
        cx.update(|cx| {
            h.update(cx, |_, w, cx| {
                probe::click(w, cx, 84., 124.);
            })
            .unwrap()
        });
        probe::until(cx, |cx| {
            state(cx).tab == 1 && panel.read(cx).recorder.is_none()
        })
        .await;
        send(cx, "f7");
        persisted(cx, "");
    })
}
