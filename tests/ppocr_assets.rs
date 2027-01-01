#![cfg(feature = "ppocr-test")]
use pinpix::{ocr::models, task::Cancel};
use std::path::Path;

#[test]
fn download_verified_wheel_and_models() {
    // Explicit opt-in. Production data paths and the user's installed runtime
    // are never searched, even when the environment overrides PinPix's root.
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ppocr-fixture/ocr");
    let mut last = String::new();
    let mut percent = 0.;
    models::install(&dir, &Cancel::default(), |p| {
        assert_eq!(p.count, 3);
        assert!((1..=3).contains(&p.index));
        assert!((percent..=100.).contains(&p.percent));
        if p.stage != last {
            println!("{}", p.stage);
            last = p.stage;
        }
        percent = p.percent;
    })
    .unwrap();
    assert_eq!(percent, 100.);
    assert!(models::installed(&dir));
    assert!(models::usage(&dir) > 1 << 20);
    assert!(std::fs::read_dir(dir).unwrap().all(|p| matches!(
        p.unwrap().path().extension().and_then(|e| e.to_str()),
        Some("dll" | "onnx")
    )));
}
