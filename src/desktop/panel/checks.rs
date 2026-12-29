use super::*;
use std::prelude::v1::test;

fn with_panel<R>(
    cx: &AsyncApp,
    action: impl FnOnce(Entity<Panel>, &mut Window, &mut App) -> R,
) -> R {
    cx.update(|cx| {
        state(cx)
            .panel
            .unwrap()
            .update(cx, |view, w, cx| {
                let root = view.downcast::<Root>().ok().unwrap();
                let panel = root
                    .read(cx)
                    .view()
                    .clone()
                    .downcast::<Panel>()
                    .ok()
                    .unwrap();
                action(panel, w, cx)
            })
            .unwrap()
    })
}
#[test]
fn pages_inputs_and_recording() {
    probe::run(async |cx| {
        cx.update(|cx| show(cx, 0));
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        probe::tick(cx).await;
        for i in [1, 2, 3, 4, 0, 2] {
            with_panel(cx, |_, w, cx| {
                probe::click(w, cx, 84., 110. + i as f32 * 47.)
            });
            probe::until(cx, |cx| state(cx).tab == i).await;
            probe::tick(cx).await;
            with_panel(cx, |panel, w, cx| {
                assert_eq!(panel.read(cx).tab, i);
                if i == 1 {
                    let input = panel.read(cx).inputs["gen.watermark"].clone();
                    input.update(cx, |input, cx| input.set_value("联调 PinPix", w, cx));
                }
                if i == 3 {
                    let input = panel.read(cx).inputs["ai.model_name"].clone();
                    input.update(cx, |input, cx| input.set_value("test-model", w, cx));
                }
            });
        }
        with_panel(cx, |_, w, cx| probe::click(w, cx, 719., 123.));
        probe::tick(cx).await;
        with_panel(cx, |p, w, cx| {
            assert!(p.read(cx).recorder.is_some());
            w.dispatch_keystroke(Keystroke::parse("ctrl-alt-z").unwrap(), cx);
        });
        probe::tick(cx).await;
        with_panel(cx, |panel, w, cx| {
            let s = &state(cx).settings;
            assert_eq!(s.hotkeys.capture, "Ctrl+Alt+Z");
            assert_eq!(s.ai.model, "test-model");
            assert_eq!(s.watermark_text, "联调 PinPix");
            assert!(panel.read(cx).recorder.is_none());
            probe::click(w, cx, 719., 123.);
            edit(cx).settings.language = "en".into();
            edit(cx).settings.theme = "dark".into();
            apply_settings(cx);
            edit(cx).tab = 1;
        });
        probe::tick(cx).await;
        with_panel(cx, |panel, w, cx| {
            assert!(panel.read(cx).recorder.is_none());
            assert_eq!(t(cx, "nav.general"), "General");
            assert!(palette(cx).dark);
            w.remove_window();
        });
        probe::until(cx, |cx| state(cx).panel.is_none()).await;
    });
}
