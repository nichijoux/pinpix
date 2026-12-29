#![cfg(feature = "ppocr-test")]
//! Real CPU inference, two polarities, real wall clock idle reclamation.
//! Prepare test assets once with '--features ppocr-test --test ppocr_assets'.
use pinpix::{
    geometry::rect,
    ocr::{Recognition, Service, models},
    task::Cancel,
};
use std::{
    fs,
    path::Path,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{Win32::System::LibraryLoader::GetModuleHandleW, core::HSTRING};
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
fn paddle_printed_text_and_wall_clock_release() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ppocr-fixture/ocr");
    let dir = tempfile::tempdir().unwrap();
    for file in [
        models::DET,
        models::REC,
        models::DLL,
        "onnxruntime_providers_shared.dll",
    ] {
        fs::copy(source.join(file), dir.path().join(file)).unwrap();
    }
    let loaded = || unsafe {
        GetModuleHandleW(&HSTRING::from(dir.path().join(models::DLL).as_os_str())).is_ok()
    };
    let service = Service::new(dir.path().to_owned());
    assert!(!loaded());
    let stop = Cancel::default();
    let single = Arc::new(image::RgbaImage::from_pixel(320, 80, image::Rgba([255; 4])));
    service.paddle(&single, &stop).unwrap();
    let light = Arc::new(
        image::load_from_memory(include_bytes!("../testdata/behavior/ocr-zh-en.png"))
            .unwrap()
            .to_rgba8(),
    );
    let mut dark = (*light).clone();
    image::imageops::invert(&mut dark);
    check(service.paddle(&light, &stop).unwrap());
    assert!(loaded());
    println!("first inference complete");
    sleep(Duration::from_secs(35));
    assert!(loaded());
    check(service.paddle(&Arc::new(dark), &stop).unwrap());
    println!("second inference complete");
    let last = Instant::now();
    sleep(Duration::from_secs(56));
    assert!(loaded(), "old timer discarded active sessions");
    while loaded() && last.elapsed() < Duration::from_secs(70) {
        sleep(Duration::from_millis(100));
    }
    assert!(!loaded(), "ONNX Runtime still loaded");
    assert!(last.elapsed() >= Duration::from_secs(59));
    println!("idle unload after {:?}", last.elapsed());
    check(service.paddle(&light, &stop).unwrap());
    assert!(loaded());
    for _ in 0..2 {
        service.release().unwrap();
        assert!(!loaded())
    }
    check(service.paddle(&light, &stop).unwrap());
    service.uninstall().unwrap();
    assert!(!loaded());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
