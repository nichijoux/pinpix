use super::*;
use crate::geometry::pt;
use std::time::Instant;
#[path = "../../../tests/support/timing.rs"]
mod metrics;

#[test]
fn full_hd_memory_dc_first_copy_and_reuse() {
    let region = Rect::xywh(-1920, 0, 1920, 1080);
    let source = Grabber::new(region).unwrap();
    unsafe {
        PatBlt(source.memory, 0, 0, 1920, 1080, BLACKNESS)
            .ok()
            .unwrap();
    }
    let mut reused = Grabber::new(region).unwrap();
    let mut dest = RgbaImage::new(0, 0);
    reused.read_dc(source.memory, pt(0, 0), &mut dest).unwrap();
    let addr = dest.as_ptr();
    for round in 1..=5 {
        let mut cold = Vec::new();
        let mut warm = Vec::new();
        for i in 0..30 {
            unsafe {
                SetPixel(
                    source.memory,
                    1919,
                    1079,
                    windows::Win32::Foundation::COLORREF(0x123400 + i),
                );
            }
            let start = Instant::now();
            let mut grabber = Grabber::new(region).unwrap();
            let mut copy = RgbaImage::new(0, 0);
            grabber.read_dc(source.memory, pt(0, 0), &mut copy).unwrap();
            cold.push(start.elapsed());
            let start = Instant::now();
            reused.read_dc(source.memory, pt(0, 0), &mut dest).unwrap();
            warm.push(start.elapsed());
            assert_eq!(addr, dest.as_ptr());
            assert_eq!(copy, dest);
            assert_eq!(dest[(1919, 1079)].0, [i as u8, 52, 18, 255]);
        }
        metrics::report("GdiFirst", round, &mut cold);
        metrics::report("GdiReuse", round, &mut warm);
    }
}
