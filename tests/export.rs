use image::{Rgba, RgbaImage};
use pinpix::{
    canvas::{Annotation, Style, Tool, pos},
    export::*,
};
use std::sync::Arc;
fn extract_jpeg(pdf: &[u8]) -> &[u8] {
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let text = String::from_utf8_lossy(pdf);
    assert!(text.contains("/MediaBox [0 0 72.00 36.00]"));
    let start: usize = text
        .rsplit_once("startxref\n")
        .unwrap()
        .1
        .lines()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let xref = std::str::from_utf8(&pdf[start..]).unwrap();
    assert!(xref.starts_with("xref\n0 6\n"));
    let mut stream = None;
    for (i, line) in xref.lines().skip(3).take(5).enumerate() {
        let offset: usize = line[..10].parse().unwrap();
        let data = &pdf[offset..];
        assert!(data.starts_with(format!("{} 0 obj\n", i + 1).as_bytes()));
        if i == 3 {
            let end = data.windows(7).position(|s| s == b"stream\n").unwrap();
            let head = std::str::from_utf8(&data[..end]).unwrap();
            assert!(head.contains("/Filter /DCTDecode"));
            let n: usize = head
                .split("/Length ")
                .nth(1)
                .unwrap()
                .split_whitespace()
                .next()
                .unwrap()
                .parse()
                .unwrap();
            let start = end + 7;
            assert!(data[start + n..].starts_with(b"\nendstream"));
            stream = Some(&data[start..start + n]);
        }
    }
    stream.unwrap()
}
#[test]
fn larger_backing_storage_never_reaches_image_outputs() {
    use pinpix::{canvas::bgra_copy, history, native::clipboard};
    let expected = RgbaImage::from_pixel(19, 7, Rgba([30, 20, 60, 255]));
    let mut bytes = expected.as_raw().clone();
    bytes.extend_from_slice(&[0, 1, 2, 3, 4, 5]);
    let padded = RgbaImage::from_raw(19, 7, bytes).unwrap();
    assert_eq!(clipboard::dib(&padded), clipboard::dib(&expected));
    assert_eq!(bgra_copy(&padded), bgra_copy(&expected));
    assert_eq!(
        history::encode(&padded).unwrap(),
        history::encode(&expected).unwrap()
    );
    for fmt in Format::VALUES {
        assert_eq!(
            encode(&padded, fmt, 90).unwrap(),
            encode(&expected, fmt, 90).unwrap()
        );
    }
}

#[test]
fn static_images_and_pdf_page() {
    let input = Arc::new(RgbaImage::from_pixel(96, 48, Rgba([20, 60, 184, 255])));
    let plain = Source::new(input.clone(), &[]);
    assert!(Arc::ptr_eq(&plain.render(&Style::default()), &input));
    let mark = Annotation {
        kind: Tool::Rect,
        start: pos(48., 0.),
        end: pos(96., 48.),
        filled: true,
        color: [202, 33, 47, 255],
        ..Default::default()
    };
    let source = Source::new(input.clone(), &[mark]);
    let img = source.render(&Style::default());
    for name in ["png", "jpg", "webp", "pdf", "JPG", "unknown"] {
        let fmt = Format::parse(name);
        let bytes = encode(&img, fmt, 92).unwrap();
        let data = if fmt == Format::Pdf {
            extract_jpeg(&bytes)
        } else {
            &bytes
        };
        let decoded = image::load_from_memory(data).unwrap().into_rgba8();
        assert_eq!(decoded.dimensions(), (96, 48));
        for (x, _, px) in decoded.enumerate_pixels() {
            let wanted = if x < 48 {
                [20, 60, 184, 255]
            } else {
                [202, 33, 47, 255]
            };
            if matches!(fmt, Format::Jpeg | Format::Pdf) {
                if (40..56).contains(&x) {
                    continue;
                }
                for k in 0..3 {
                    assert!(px[k].abs_diff(wanted[k]) <= 3)
                }
                assert_eq!(px[3], 255);
            } else {
                assert_eq!(px.0, wanted);
            }
        }
        assert_eq!(input.get_pixel(91, 42).0, [20, 60, 184, 255]);
    }
}
#[test]
fn transparency_quality_and_limits() {
    let mut img = RgbaImage::new(24, 19);
    img.put_pixel(3, 2, Rgba([0, 255, 0, 128]));
    img.put_pixel(20, 17, Rgba([240, 0, 0, 255]));
    for format in Format::VALUES {
        assert!(encode(&RgbaImage::new(0, 0), format, 50).is_err());
        let reference = encode(&img, format, 90).unwrap();
        for q in [-1, 0, 101] {
            assert_eq!(reference, encode(&img, format, q).unwrap())
        }
        if matches!(format, Format::Png | Format::WebP) {
            assert_eq!(
                image::load_from_memory(&reference).unwrap().into_rgba8(),
                img
            );
        }
    }
    assert!(encode(&RgbaImage::new(16385, 1), Format::WebP, 80).is_err());
    for (n, expected) in [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1.0 KB"),
        (1536, "1.5 KB"),
        (1048576, "1.00 MB"),
    ] {
        assert_eq!(size_text(n), expected)
    }
}
#[test]
fn lossless_preview_reuses_bytes_only_for_the_same_render_and_format() {
    let base = Arc::new(RgbaImage::from_pixel(84, 60, Rgba([4, 8, 9, 255])));
    let (worker, rx) = Preview::new(Source::new(base.clone(), &[])).unwrap();
    let preview = |format, quality, shadow_size| {
        let request = Request {
            format,
            quality,
            style: Style {
                shadow_size,
                ..Default::default()
            },
        };
        worker.submit(request.clone());
        let reply = rx.recv_blocking().unwrap();
        assert_eq!(reply.request, request);
        let out = reply.result.unwrap();
        let rendered = out.rendered.upgrade().unwrap();
        assert_eq!(rendered.as_ref(), &out.thumb);
        assert_eq!(Arc::ptr_eq(&rendered, &base), shadow_size == 0);
        assert_eq!(
            out.bytes.as_ref(),
            encode(&out.thumb, format, quality).unwrap()
        );
        out.bytes
    };
    for format in [Format::Png, Format::WebP] {
        let a = preview(format, 65, 0);
        assert!(Arc::ptr_eq(&a, &preview(format, 95, 0)));
        assert_ne!(a, preview(format, 65, 5));
    }
    for format in [Format::Jpeg, Format::Pdf] {
        assert_ne!(preview(format, 30, 0), preview(format, 99, 0));
    }
    worker.submit(Request {
        style: Style {
            shadow_size: 2,
            ..Default::default()
        },
        ..Default::default()
    });
    let first = rx.recv_blocking().unwrap().result.unwrap();
    assert!(first.rendered.upgrade().is_some());
    worker.submit(Request::default());
    let second = rx.recv_blocking().unwrap().result.unwrap();
    assert!(first.rendered.upgrade().is_none());
    assert!(Arc::ptr_eq(&base, &second.rendered.upgrade().unwrap()));
}

#[test]
fn preview_coalesces_errors_and_detaches_path() {
    let base = Arc::new(RgbaImage::new(16385, 3));
    let mut marks = [Annotation {
        kind: Tool::Brush,
        points: vec![pos(0., 0.), pos(4., 2.)],
        stroke_width: 3.,
        color: [255; 4],
        ..Default::default()
    }];
    let src = Source::new(base.clone(), &marks);
    marks[0].points.clear();
    assert_eq!(src.marks[0].points.len(), 2);
    let (worker, rx) = Preview::new(src).unwrap();
    for i in 0..50 {
        worker.submit(Request {
            quality: i,
            ..Default::default()
        });
    }
    let end = loop {
        let event = rx.recv_blocking().unwrap();
        if event.request.quality == 49 {
            break event.result.unwrap();
        }
    };
    assert_eq!(end.dimensions, base.dimensions());
    assert_eq!(end.thumb.dimensions(), (460, 1));
    assert_eq!(
        image::load_from_memory(&end.bytes)
            .unwrap()
            .into_rgba8()
            .get_pixel(0, 0)
            .0,
        [255; 4]
    );
    worker.submit(Request {
        format: Format::WebP,
        ..Default::default()
    });
    assert!(rx.recv_blocking().unwrap().result.is_err());
    drop(worker);
    assert!(rx.recv_blocking().is_err());
}
