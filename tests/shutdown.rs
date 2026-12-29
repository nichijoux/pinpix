use image::{Rgba, RgbaImage};
use pinpix::{
    record::{Clip, Format},
    task::{Cancel, Jobs},
};
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[test]
fn cancel_background_jobs_and_drain_after_owned_cleanup() {
    let jobs = Jobs::default();
    let done = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..12 {
            let token = Cancel::default();
            let lease = jobs.start(token.clone());
            let signal = &done;
            scope.spawn(move || {
                let _task = lease;
                token.wait(Duration::from_secs(5)).unwrap_err();
                thread::sleep(Duration::from_millis(40));
                signal.fetch_add(1, Ordering::AcqRel);
            });
        }
        assert!(!jobs.idle());
        jobs.close();
        jobs.close();
        jobs.wait();
        assert_eq!(done.load(Ordering::Acquire), 12);
        assert!(jobs.idle());
        let late = Cancel::default();
        let lease = jobs.start(late.clone());
        assert!(late.stopped());
        drop(lease);
        assert!(jobs.idle());
    });
}

#[test]
fn shutdown_cancels_in_flight_writers_before_replacement() {
    let a = Arc::new(RgbaImage::from_pixel(960, 540, Rgba([10, 100, 210, 255])));
    let b = Arc::new(RgbaImage::from_pixel(960, 540, Rgba([240, 210, 100, 255])));
    let clip = Clip::raw([a, b].into_iter().cycle().take(300).collect(), 15);
    for format in Format::VALUES {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(format!("original.{}", format.ext()));
        fs::write(&target, b"previous").unwrap();
        let stop = Cancel::default();
        thread::scope(|scope| {
            let worker = scope.spawn(|| clip.export_with_cancel(&target, format, &stop));
            let started = Instant::now();
            while !fs::read_dir(dir.path()).unwrap().any(|f| {
                f.unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".pinpix-")
            }) {
                assert!(!worker.is_finished() && started.elapsed() < Duration::from_secs(8));
                thread::sleep(Duration::from_millis(1));
            }
            stop.cancel();
            let err = worker.join().unwrap().unwrap_err();
            assert!(err.to_string().contains("cancelled"), "{format:?}: {err:#}");
        });
        assert_eq!(fs::read(&target).unwrap(), b"previous");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(clip.export_with_cancel(&target, format, &stop).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
