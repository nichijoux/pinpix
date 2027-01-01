use super::*;

#[test]
fn lookup_matches_scalar_for_every_half_float() {
    let words: Vec<_> = (0..=u16::MAX)
        .flat_map(|v| [v, 0x3c00, 0x3800, 0])
        .collect();
    for white in [80., 203.6] {
        let img = tone_rows(256, 256, white, words.chunks(256 * 4)).unwrap();
        for (v, pixel) in (0..=u16::MAX).zip(img.pixels()) {
            assert_eq!(pixel.0, tone_pixel([v, 0x3c00, 0x3800], white), "{v:#06x}");
        }
    }
}

#[test]
fn highlight_lookup_retains_srgb_rounding_and_mixed_channels() {
    for n in 0..255 {
        let encoded = (n as f64 + 0.5) / 255.;
        let x = if encoded <= 0.04045 {
            encoded / 12.92
        } else {
            ((encoded + 0.055) / 1.055).powf(2.4)
        };
        for value in [x.next_down(), x, x.next_up()] {
            assert_eq!(lookup(value), srgb(value), "{n} {value}");
        }
    }
    for white in [80., 203.6, 1000., f64::NAN] {
        let map = ToneMap::new(white);
        for n in 0..=u16::MAX {
            let [r, g, b] = [n, n.rotate_left(5), n.wrapping_mul(193)];
            assert_eq!(
                map.convert([r, g, b, 0]),
                tone_pixel([r, g, b], white),
                "{n:#06x}"
            );
        }
    }
}

#[test]
fn exact_white_level_boundaries_channels_pitch_and_short_rows() {
    let pixels = [0x3c00, 0x3800, 0xbc00, 0, 0x4000, 0x3c00, 0x3800, 0x3c00];
    for (nits, want) in [
        (80., [255, 188, 0, 255, 255, 225, 165, 255]),
        (240., [156, 113, 0, 255, 213, 156, 113, 255]),
        (79., [156, 113, 0, 255, 213, 156, 113, 255]),
        (1001., [156, 113, 0, 255, 213, 156, 113, 255]),
        (1000., [80, 56, 0, 255, 111, 80, 56, 255]),
    ] {
        let img = tone_rows(2, 1, nits, std::iter::once(pixels.as_slice())).unwrap();
        assert_eq!(img.dimensions(), (2, 1));
        assert_eq!(img.as_raw().as_slice(), want);
        let rows = [pixels.as_slice(), &pixels[4..]];
        let img = tone_rows(1, 2, nits, rows.into_iter()).unwrap();
        assert_eq!(img.as_raw().as_slice(), want);
    }
    assert!(tone_rows(0, 0, 80., std::iter::empty()).is_err());
    assert!(tone_rows(1, 1, 80., std::iter::empty()).is_err());
    assert!(tone_rows(1, 1, 80., std::iter::once(&pixels[..3])).is_err());
    assert!(tone_rows(2, 2, 80., std::iter::once(pixels.as_slice())).is_err());
}

/// Read display geometry and advanced-color metadata only. Never acquire a
/// frame or probe other applications.
#[cfg(feature = "resource-test")]
#[test]
fn current_display_geometry_without_capturing_pixels() {
    use crate::native::capture;
    use windows::Win32::UI::HiDpi::*;
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    assert!(!previous.is_invalid());
    let displays = capture::monitors();
    let union = capture::virtual_desktop();
    unsafe {
        let _ = SetThreadDpiAwarenessContext(previous);
    }
    assert_eq!(displays.iter().filter(|m| m.primary).count(), 1);
    assert_eq!(
        displays.iter().map(|m| m.bounds).reduce(|r, b| r.union(b)),
        Some(union)
    );
    for m in displays {
        assert_eq!(m.bounds.intersect(m.work), m.work);
        assert!(!m.work.empty() && m.scale > 0.);
        println!(
            "DISPLAY,primary={},bounds={:?},scale={},advanced_color_white_nits={:?}",
            m.primary,
            m.bounds,
            m.scale,
            white_level(&m.name)
        );
    }
}
