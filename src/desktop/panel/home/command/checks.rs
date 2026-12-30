use super::*;
use std::prelude::v1::test;

#[test]
fn cached_titles_track_theme_language_and_key_without_retaining_old_text() {
    probe::run(async |cx| {
        cx.update(|cx| {
            edit(cx).settings.theme = "light".into();
            apply_theme(cx);
            show(cx, 0);
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        let (h, v) = cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            (h, probe::root::<Panel>(h, cx))
        });
        let draw = || {
            cx.update(|cx| {
                h.update(cx, |_, w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                })
                .unwrap();
                let faces = &v.read(cx).command_faces.0;
                assert!(faces.len() <= 4);
                faces.get("scan").map(Rc::downgrade)
            })
        };
        let first = draw().unwrap();
        assert!(first.ptr_eq(&draw().unwrap()));
        cx.update(|cx| {
            let text = first.upgrade().unwrap();
            assert_eq!(text.title.text.as_ref(), t(cx, "home.capture_rect"));
            assert_eq!(text.hint.text.as_ref(), "Ctrl+1");
            assert!(!text.dark);
            let s = edit(cx);
            s.settings.theme = "dark".into();
            s.settings.language = "en".into();
            s.settings.hotkeys.capture = "Alt+8".into();
            apply_settings(cx);
        });
        let next = draw().unwrap();
        assert!(first.upgrade().is_none());
        {
            let text = next.upgrade().unwrap();
            assert_eq!(text.title.text.as_ref(), "Area Capture");
            assert_eq!(text.hint.text.as_ref(), "Alt+8");
            assert!(text.dark);
        }
        // Font metrics vary between desktop Windows and hosted runners.
        let short_width = next.upgrade().unwrap().hint.width;
        let shortcut = "Ctrl+Alt+Shift+Super+PageDown";
        cx.update(|cx| edit(cx).settings.hotkeys.capture = shortcut.into());
        let wide = draw().unwrap();
        assert!(next.upgrade().is_none());
        {
            let text = wide.upgrade().unwrap();
            assert_eq!(text.hint.text.as_ref(), shortcut);
            assert!(text.hint.width > short_width);
        }
        cx.update(|cx| edit(cx).settings.hotkeys.capture.clear());
        assert!(draw().is_none() && wide.upgrade().is_none());
        cx.update(|cx| close(Some(h), cx));
    });
}
