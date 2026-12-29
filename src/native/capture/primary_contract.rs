use super::*;

#[test]
fn primary_is_independent_of_list_order_and_fallback_only_for_absence() {
    let left = Monitor {
        id: 1,
        name: "Left".into(),
        primary: false,
        bounds: Rect::xywh(-1600, -200, 1600, 900),
        work: Rect::default(),
        scale: 1.25,
    };
    let main = Monitor {
        id: 2,
        name: "Main".into(),
        primary: true,
        bounds: Rect::xywh(0, 0, 1920, 1080),
        work: Rect::default(),
        scale: 1.5,
    };
    for displays in [
        vec![left.clone(), main.clone()],
        vec![main.clone(), left.clone()],
    ] {
        let img = primary_from(
            &displays,
            |m| {
                assert_eq!(m.id, 2);
                Ok(RgbaImage::new(m.bounds.w() as _, m.bounds.h() as _))
            },
            || panic!("unexpected fallback"),
        )
        .unwrap();
        assert_eq!(img.dimensions(), (1920, 1080));
        let error = primary_from(
            &displays,
            |_| anyhow::bail!("capture failed"),
            || panic!("failed capture cannot be replaced with a virtual desktop image"),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "capture failed");
    }
    for displays in [vec![left], Vec::new()] {
        let img = primary_from(
            &displays,
            |_| panic!("no primary"),
            || Ok(RgbaImage::new(3520, 1280)),
        )
        .unwrap();
        assert_eq!(img.dimensions(), (3520, 1280));
    }
}
