//! Release-only workload with real elapsed time. Use two GDI memory DCs,
//! never the user's display, cursor, keyboard, or clipboard.
use super::*;
use crate::{
    geometry::pt,
    record::{Format, Options, Reader, Recorder, Source},
};
use std::{
    fs, thread,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::COLORREF;
#[path = "../../../tests/support/resources.rs"]
mod resources;
use resources::Snapshot;

struct ClockImage {
    source: Grabber,
    dest: Grabber,
    n: u32,
}
impl Source for ClockImage {
    fn read(&mut self, out: &mut RgbaImage) -> Result<()> {
        unsafe {
            SetPixel(self.source.memory, 1919, 1079, COLORREF(0x9f0000 | self.n));
        }
        self.dest.read_dc(self.source.memory, pt(0, 0), out)?;
        self.n += 1;
        Ok(())
    }
}

#[test]
fn full_duration_1080p_automatic_stop_and_spill() {
    let options = Options {
        region: Rect::xywh(-1920, 0, 1920, 1080),
        ..Default::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let start = Instant::now();
    Snapshot::read().show(0);
    let rec = Recorder::start(options, dir.path().into(), |r| {
        let source = Grabber::new(r)?;
        let dest = Grabber::new(r)?;
        unsafe {
            PatBlt(source.memory, 0, 0, 1920, 1080, BLACKNESS).ok()?;
        }
        Ok(ClockImage { source, dest, n: 0 })
    })
    .unwrap();
    let mut report = 150;
    loop {
        if rec.done.try_recv().is_ok() || rec.done.is_closed() {
            break;
        }
        let count = rec.status().count;
        if count >= report {
            Snapshot::read().show(count);
            report += 150;
        }
        assert!(
            start.elapsed() < Duration::from_secs(240),
            "recorder did not finish"
        );
        thread::sleep(Duration::from_millis(50));
    }
    let outcome = rec.stop().unwrap();
    let wall = start.elapsed();
    let status = rec.status();
    println!("elapsed={wall:?} status={status:?}");
    assert!(outcome.error.is_none(), "{:?}", outcome.error);
    let mut clip = outcome.clip;
    assert_eq!((clip.len(), clip.fps(), status.missed), (1800, 15, 0));
    assert_eq!(clip.duration(), Duration::from_secs(120));
    assert!(wall >= Duration::from_secs(119));
    drop(rec);
    let files = fs::read_dir(dir.path())
        .unwrap()
        .collect::<std::io::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(files.len(), 1);
    println!("spill={} bytes", files[0].metadata().unwrap().len());
    let mut tail = clip.trim(1795, 1799);
    let mut target = RgbaImage::new(0, 0);
    let mut reader = Reader::default();
    for i in 0..1800 {
        reader.read(&clip, i, &mut target).unwrap();
        assert_eq!(
            target.get_pixel(1919, 1079).0,
            [i as u8, (i >> 8) as u8, 0x9f, 255]
        );
        assert_eq!(target.get_pixel(0, 0).0, [0, 0, 0, 255]);
    }
    clip.close();
    Snapshot::read().show(1800);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let path = dir.path().join("tail.mp4");
    tail.export(&path, Format::Mp4).unwrap();
    tail.close();
    fs::remove_file(path).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    Snapshot::read().show(1801);
}
