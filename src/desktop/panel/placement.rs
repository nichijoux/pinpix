use super::*;
use pinpix::geometry::rect;
use std::prelude::v1::test;

fn monitor(area: Rect, scale: f32, primary: bool) -> capture::Monitor {
    capture::Monitor {
        id: if primary { 1 } else { 2 },
        name: "synthetic".into(),
        bounds: area,
        work: rect(area.l, area.t, area.r, area.b - 40),
        scale,
        primary,
    }
}
#[test]
fn physical_origin_uses_largest_display_current_dpi_and_reachable_work_area() {
    let screens = [
        monitor(rect(0, 0, 1920, 1080), 1., true),
        monitor(rect(-2240, -320, 0, 1120), 1.5, false),
    ];
    let pos = Placement {
        x: 21,
        y: 43,
        width: 900,
        height: 600,
        pixel_x: -700,
        pixel_y: 90,
        pixel_width: 1024,
        pixel_height: 700,
        ..Default::default()
    };
    assert_eq!(pos.restore(&screens), Some(Rect::xywh(-700, 90, 1350, 900)));
    let mut moved = pos;
    moved.pixel_x = -300;
    assert_eq!(
        moved.restore(&screens),
        Some(Rect::xywh(-300, 90, 900, 600))
    );
    moved.pixel_x = 1820;
    moved.pixel_y = 990;
    assert_eq!(
        moved.restore(&screens),
        Some(Rect::xywh(1820, 990, 900, 600))
    );
    moved.pixel_x += 1;
    let centered = Rect::xywh(510, 220, 900, 600);
    assert_eq!(moved.restore(&screens), Some(centered));
    moved.pixel_x = -1900;
    assert_eq!(moved.restore(&screens[..1]), Some(centered));
    moved.pixel_width = 0;
    moved.pixel_height = 0;
    assert_eq!(moved.restore(&screens), Some(centered));
    assert_eq!(
        moved.restore(&screens[..1]),
        Some(Rect::xywh(21, 43, 900, 600))
    );
    moved.width = 5000;
    moved.height = 5000;
    moved.x = -5000;
    assert_eq!(moved.restore(&screens[..1]), Some(screens[0].work));
    assert_eq!(Placement::default().restore(&screens), None);
}
#[test]
fn legacy_json_restores_real_window_and_preserves_sibling_state() {
    probe::run(async |cx| {
        let (file,expected)=cx.update(|cx|{
            let primary=capture::monitors().into_iter().find(|m|m.primary).unwrap();
            let file=Placement::file(cx);
            let legacy=serde_json::json!({
                "another.window":{"maximized":true,"sentinel":42},
                "pinpix.main.panel":{"x":12,"y":54,"width":800,"height":540,"maximized":false,"fullScreen":false,
                    "pixelX":84,"pixelY":62,"pixelWidth":800,"pixelHeight":540}
            });
            fs::write(&file,serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();
            let expected=Rect::xywh(84,62,(800.*primary.scale).round() as i32,(540.*primary.scale).round() as i32);
            show(cx,0);
            (file,expected)
        });
        probe::until(cx, |cx| state(cx).panel.is_some()).await;
        probe::tick(cx).await;
        cx.update(|cx| {
            let h = state(cx).panel.unwrap();
            h.update(cx, |_, w, _| {
                assert_eq!(win::outer(win::hwnd(w)).unwrap(), expected);
            })
            .unwrap();
            save_placement(cx);
            close(Some(h), cx);
        });
        probe::until(cx, |cx| state(cx).panel.is_none()).await;
        let doc: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(doc["another.window"]["sentinel"], 42);
        assert_eq!(doc[KEY]["pixelX"], 84);
        assert_eq!(doc[KEY]["pixelY"], 62);
        assert_eq!(doc[KEY]["pixelWidth"], expected.w());
        assert_eq!(doc[KEY]["width"], 800);
        assert_eq!(doc[KEY]["fullScreen"], false);
    })
}
