#![cfg(feature = "winrt-test")]
use pinpix::{
    geometry::rect,
    ocr::{Recognition, system},
    task::Cancel,
};
fn sample(dark: bool) -> image::RgbaImage {
    let mut img = image::load_from_memory(include_bytes!("../testdata/behavior/ocr-zh-en.png"))
        .unwrap()
        .to_rgba8();
    if dark {
        image::imageops::invert(&mut img);
    }
    img
}
fn check(got: Recognition) {
    assert_eq!(got.text, "截图测试 2026\nPinPix 12345");
    assert_eq!(got.lines, ["截图测试 2026", "PinPix 12345"]);
    let mut words = [String::new(), String::new()];
    for w in got.words {
        assert!((0..2).contains(&w.line));
        assert!(!w.rect.empty());
        assert_eq!(w.rect, w.rect.intersect(rect(0, 0, 560, 200)));
        assert!(
            !w.rect
                .intersect(rect(35, 36 + 83 * w.line, 390, 90 + 83 * w.line))
                .empty()
        );
        words[w.line as usize].push_str(&w.text);
    }
    assert_eq!(words, ["截图测试2026", "PinPix12345"]);
}
#[test]
fn windows_ocr_both_polarities() {
    for dark in [false, true] {
        check(system(&sample(dark), &Cancel::default()).unwrap());
    }
}
