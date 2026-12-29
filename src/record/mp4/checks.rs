use super::*;
use crate::record::Format;
use image::Rgba;
use std::{fs, sync::Arc};

#[test]
fn mp4_validation_precedes_output() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("原始.mp4");
    for (n, w, h, fail, expect) in [
        (0, 0, 0, false, "no frames"),
        (1, 0, 0, true, "synthetic read failure"),
        (1, 0, 0, false, "empty first frame"),
        (2, 15, 64, false, "frame too small (15x64)"),
        (2, 64, 15, false, "frame too small (64x15)"),
    ] {
        let mut calls = 0;
        let error = encode(&target, n, 0, |i, dst| {
            assert_eq!(i, 0);
            calls += 1;
            if fail {
                anyhow::bail!("synthetic read failure");
            }
            *dst = RgbaImage::new(w, h);
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains(expect));
        assert_eq!(calls, n.min(1));
        assert!(!target.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}

#[test]
fn mf_stream_and_late_failure_preserve_target() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("原始.mp4");
    fs::write(&target, b"safe").unwrap();
    let frame = Arc::new(RgbaImage::from_pixel(160, 96, Rgba([228, 30, 17, 255])));
    let invalid = Clip::raw(vec![frame.clone(), Arc::new(RgbaImage::new(10, 10))], 10);
    let err = invalid.export(&target, Format::Mp4).unwrap_err();
    assert!(err.to_string().contains("invalid frame 1"), "{err:#}");
    assert_eq!(fs::read(&target).unwrap(), b"safe");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let ok = Clip::raw(vec![frame; 5], 0);
    ok.export(&target, Format::Mp4).unwrap();
    let bytes = fs::read(&target).unwrap();
    for key in [b"ftyp", b"mdat", b"avc1", b"moov"] {
        assert!(bytes.windows(4).any(|b| b == key));
    }
    fs::remove_file(target).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
