//! Match each isolated computational workload in testdata/behavior/benchmarks.txt.
//! See the private-desktop test for HistoryPanel. No Go runtime or toolchain
//! is needed. Optional previously captured raw fixtures are checked by CRC.
#[path = "../tests/support/memory.rs"]
mod memory;
use image::{Rgba, RgbaImage};
use pinpix::{
    canvas::{self, Annotation, Tool, pos},
    editor::{Editor, Shape},
    geometry::{Rect, pt, rect},
    record::{Cache, Clip, Format},
    settings::{Profile, Settings},
    snap::{self, Node},
    stitch::{Direction, Stitcher, View},
};
use std::{
    env, fs,
    hint::black_box,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

fn texture(name: &str, w: u32, h: u32, seed: u32, crc: u32) -> RgbaImage {
    if let Some(dir) = env::var_os("PINPIX_BENCH_DATA") {
        let data = fs::read(PathBuf::from(dir).join(format!("{name}.rgba"))).unwrap();
        assert_eq!(data.len(), (4 * w * h) as usize);
        assert_eq!(crc32fast::hash(&data), crc);
        return RgbaImage::from_raw(w, h, data).unwrap();
    }
    texture_generated(w, h, seed)
}
fn texture_generated(w: u32, h: u32, mut seed: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let [a, b, c, _] = seed.to_le_bytes();
        Rgba([a, b, c, 255])
    })
}
fn sample(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([x as u8, (3 * y) as u8, (x * y) as u8, 255])
    })
}
fn effect() -> RgbaImage {
    let mut image = RgbaImage::new(1920, 1080);
    for (i, p) in image.iter_mut().enumerate() {
        *p = ((i * 1451) ^ (i >> 8)) as u8;
    }
    image
}

#[derive(Default, Copy, Clone)]
struct Metrics {
    memory: usize,
    disk: u64,
    size: usize,
}

fn bench(name: &str, batch: usize, mut f: impl FnMut() -> Metrics) {
    if let Some(filter) = std::env::args().find(|s| s.starts_with("--case="))
        && !name.contains(&filter[7..])
    {
        return;
    }
    let ms = env::var("PINPIX_BENCH_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1000u64);
    for _ in 0..batch {
        black_box(f());
    }
    for round in 1..=5 {
        let mut times = Vec::with_capacity(4096);
        let mut count = memory::Count::default();
        let mut last = Metrics::default();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) || times.len() < 3 {
            let t = Instant::now();
            let (_, alloc) = memory::measure(|| {
                for _ in 0..batch {
                    last = black_box(f());
                }
            });
            times.push(t.elapsed().as_nanos() as u64);
            count.bytes += alloc.bytes;
            count.calls += alloc.calls;
        }
        times.sort_unstable();
        let n = (batch * times.len()) as u64;
        let ns = times.iter().sum::<u64>() as f64 / n as f64;
        let p95 = times[(times.len() * 95).div_ceil(100) - 1] as f64 / batch as f64;
        let peak = times.last().copied().unwrap() as f64 / batch as f64;
        println!(
            "PINPIX,{name},{round},{n},{ns:.2},{p95:.2},{peak:.2},{:.1},{:.1},{},{},{}",
            count.bytes as f64 / n as f64,
            count.calls as f64 / n as f64,
            last.memory,
            last.disk,
            last.size
        );
    }
}

fn main() {
    if cfg!(debug_assertions) {
        println!("Use cargo bench --bench equivalence for optimized measurements");
        return;
    }
    println!(
        "Exact legacy noise and stitch inputs = {}",
        env::var_os("PINPIX_BENCH_DATA").is_some()
    );
    println!(
        "prefix,case,round,n,mean_ns,p95_ns,max_ns,bytes_per_op,allocs_per_op,cached_bytes,disk_bytes,output_bytes"
    );
    let tree: Vec<Node> = (0..100)
        .map(|i| Node {
            bounds: Rect::xywh(i * 40, 0, 40, 300),
            children: vec![Node {
                bounds: Rect::xywh(i * 40, 30, 40, 220),
                ..Default::default()
            }],
            ..Default::default()
        })
        .collect();
    assert_eq!(
        snap::at(&tree, pt(3975, 100)).unwrap().bounds,
        rect(3960, 30, 4000, 250)
    );
    bench("SnapRectAt", 4096, || {
        black_box(snap::at(black_box(&tree), black_box(pt(3975, 100))));
        Metrics::default()
    });
    let mut input = effect();
    bench("Blur", 1, || {
        canvas::blur(black_box(&mut input), rect(80, 100, 1040, 640), 10);
        Metrics::default()
    });
    // The Go synthetic image stores raw premultiplied channel bytes, including
    // RGB > A. Run CloneRGBA + erase directly in that representation.
    let img = effect();
    let stroke = Annotation {
        kind: Tool::Erase,
        stroke_width: 5.,
        points: vec![pos(1., 1.), pos(1919., 1079.)],
        ..Default::default()
    };
    let run = || {
        let mut out = img.clone();
        canvas::erase(&mut out, &stroke);
        out
    };
    assert_eq!(crc32fast::hash(&run()), 0x7e2cdd09);
    bench("SmartEraseDiagonal", 1, || {
        black_box(run());
        Metrics::default()
    });

    let page = texture("page", 1280, 5520, 42, 0xe36a838a);
    bench("StitchPreview20", 1, || {
        let mut s = Stitcher::new(Direction::Vertical, true);
        for i in 0..=20 {
            let view = View::crop(&page, Rect::xywh(0, 240 * i, 1280, 720));
            let change = s.add_view(view);
            assert!(change.appended);
            assert_eq!(change.total_h, 720 + 240 * i as usize);
            black_box(s.view());
        }
        Metrics::default()
    });
    drop(page);
    let temp = tempfile::tempdir().unwrap();
    for (name, frames, mut img) in [
        ("CaptureCache1080", 30u8, sample(1920, 1080)),
        (
            "CaptureCacheNoise1080",
            15u8,
            texture("noise", 1920, 1080, 1, 0x859229b4),
        ),
    ] {
        bench(name, 1, || {
            let mut cache = Cache::new(temp.path().to_owned(), (1920, 1080), 15);
            for i in 0..frames {
                img.as_mut()[0] = i;
                cache.push(&img).unwrap();
            }
            assert_eq!(cache.len(), frames as usize);
            Metrics {
                memory: cache.memory(),
                disk: cache.disk(),
                size: 0,
            }
        });
        if name == "CaptureCacheNoise1080" {
            bench("CaptureDistantChanges1080", 1, || {
                let mut cache = Cache::new(temp.path().to_owned(), img.dimensions(), 15);
                for i in 0..frames {
                    img.as_mut()[0] = i;
                    *img.as_mut().last_mut().unwrap() = 255 - i;
                    cache.push(&img).unwrap();
                }
                Metrics {
                    memory: cache.memory(),
                    disk: cache.disk(),
                    size: 0,
                }
            });
        }
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }
    let img = Arc::new(sample(640, 360));
    let clip = Clip::raw(vec![img; 10], 15);
    bench("AnimatedWebPIdentical", 1, || {
        let data = clip.encode(Format::WebP).unwrap();
        assert_eq!(data.len(), 692360);
        Metrics {
            size: black_box(data).len(),
            ..Default::default()
        }
    });
    // Interactive workloads independent of the legacy fixture directory.
    let frame = Arc::new(sample(64, 36));
    let clip = Clip::raw(vec![frame; 1800], 15);
    bench("ClipPreviewAndFullTrim1800", 64, || {
        let preview = black_box(&clip).clone();
        let export = clip.trim(0, 1799);
        black_box((preview, export));
        Metrics::default()
    });
    bench("Freehand4096", 1, || {
        let mut editor = Editor::new(rect(0, 0, 1920, 1080));
        editor.choose_shape(Shape::Freehand);
        editor.press(&[], pt(20, 20), false, 1.);
        for i in 0..4096 {
            editor.motion(&[], pt(20 + i % 1600, 20 + i / 5));
            black_box(editor.region);
        }
        assert_eq!(editor.region, rect(20, 20, 1619, 839));
        Metrics::default()
    });
    let stroke = Annotation {
        kind: Tool::Brush,
        points: (0..1024).map(|x| pos(x as f64, (x % 100) as f64)).collect(),
        ..Default::default()
    };
    bench("BrushHistory64", 1, || {
        let mut editor = Editor::new(rect(0, 0, 1920, 1080));
        for _ in 0..64 {
            editor.append([stroke.clone()]);
        }
        for _ in 0..24 {
            editor.undo();
        }
        assert_eq!(editor.annotations.len(), 40);
        black_box(editor);
        Metrics::default()
    });
    let page = texture_generated(2240, 1080, 42);
    bench("StitchHorizontal1080", 1, || {
        let mut s = Stitcher::new(Direction::Horizontal, true);
        for x in [0, 320] {
            assert!(
                s.add_view(View::crop(&page, Rect::xywh(x, 0, 1920, 1080)))
                    .appended
            );
        }
        assert_eq!(s.dimensions(), (2240, 1080));
        black_box(s);
        Metrics::default()
    });

    let mut settings = Settings::defaults(PathBuf::new());
    settings.ai_profiles = (0..512)
        .map(|i| Profile {
            id: format!("id-{i}"),
            name: "Team".into(),
            ..Default::default()
        })
        .collect();
    assert_eq!(settings.labels().last().unwrap(), "Team (512)");
    bench("LabelsCollide", 1, || {
        let labels = black_box(&settings).labels();
        Metrics {
            size: black_box(labels).len(),
            ..Default::default()
        }
    });

    let input = sample(1920, 1080);
    let dib = pinpix::native::clipboard::dib(&input);
    let decode = || pinpix::native::clipboard::decode_dib(black_box(&dib)).unwrap();
    assert!(decode() == input);
    bench("DibRead1080", 1, || Metrics {
        size: black_box(decode()).len(),
        ..Default::default()
    });
    for (name, kind) in [
        ("EllipseHD", Tool::Ellipse),
        ("MagnifierHD", Tool::Magnifier),
    ] {
        let a = Annotation {
            kind,
            start: pos(940., 537.),
            end: pos(1420., 710.),
            zoom_factor: 2.2,
            stroke_width: 4.,
            color: [230, 45, 60, 243],
            ..Default::default()
        };
        bench(name, 1, || {
            black_box(canvas::render(
                black_box(&input),
                std::slice::from_ref(&a),
                &Default::default(),
            ));
            Metrics::default()
        });
    }
}
