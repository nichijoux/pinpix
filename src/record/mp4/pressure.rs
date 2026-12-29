use super::*;
use std::time::Instant;
#[path = "../../../tests/support/resources.rs"]
mod resources;
use resources::Snapshot;

pub(super) fn inspect(writer: &IMFSinkWriter, stream: u32) {
    let mut stats = MF_SINK_WRITER_STATISTICS {
        cb: size_of::<MF_SINK_WRITER_STATISTICS>() as u32,
        ..Default::default()
    };
    unsafe {
        writer.GetStatistics(stream, &mut stats).unwrap();
    }
    let p = Snapshot::read();
    println!(
        "MF_QUEUE,{},{},{},{},{},{}",
        stats.qwNumSamplesReceived,
        stats.qwNumSamplesEncoded,
        stats.qwNumSamplesProcessed,
        stats.dwByteCountQueued,
        p.private,
        p.working_set
    );
}

#[test]
fn hd_stream_queue_and_storage() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("queue.mp4");
    let start = Instant::now();
    Snapshot::read().show(0);
    encode(&path, 720, 15, |i, img| {
        if i == 0 {
            *img = RgbaImage::from_fn(1920, 1080, |x, y| {
                image::Rgba([(x / 16) as u8, (y / 8) as u8, 160, 255])
            });
        }
        for bit in 0..12 {
            let c = if (i | 2048) & (1 << bit) == 0 { 0 } else { 255 };
            for y in 0..32 {
                for x in bit * 32..(bit + 1) * 32 {
                    img.put_pixel(x, y, image::Rgba([c, c, c, 255]));
                }
            }
        }
        Ok(())
    })
    .unwrap();
    let file = std::fs::read(&path).unwrap();
    assert!(file.windows(4).any(|w| w == b"moov"));
    println!("MF_TIME,720,{},{}", start.elapsed().as_millis(), file.len());
    Snapshot::read().show(720);
    std::fs::remove_file(path).unwrap();
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}
