use image::{Rgba, RgbaImage};
use pinpix::{
    canvas::{self, Tool, pos},
    editor::{Editor, Reply, Shape, pixel},
    geometry::{Rect, pt, rect},
    snap::Node,
};

fn start() -> Editor {
    Editor::new(rect(0, 0, 960, 600))
}
fn ready() -> Editor {
    let mut s = start();
    s.selected = true;
    s.region = rect(40, 50, 140, 140);
    s
}
#[test]
fn click_threshold_and_cancel() {
    let snap = rect(20, 25, 180, 150);
    let nodes = [Node {
        id: 1,
        bounds: snap,
        ..Default::default()
    }];
    for (x, y, cancel, off, expect) in [
        (87, 73, false, false, snap),
        (88, 72, false, false, rect(80, 72, 88, 80)),
        (100, 87, false, false, Rect::default()),
        (-3, 12, false, false, rect(0, 12, 80, 80)),
        (130, 125, true, false, Rect::default()),
        (80, 80, false, true, Rect::default()),
    ] {
        let mut s = start();
        s.snap_enabled = !off;
        s.press(&nodes, pt(80, 80), false, 1.);
        s.motion(&nodes, pt(130, 125));
        assert!(s.dragging() && !s.selected);
        assert_eq!(s.region, rect(80, 80, 130, 125));
        s.release(pt(x, y), cancel);
        assert_eq!(s.region, expect);
        assert_eq!(s.selected, !expect.empty());
        assert!(!s.dragging());
        if cancel {
            assert!(s.contour.is_empty())
        }
    }
}
#[test]
fn selection_handles_and_minimum() {
    for (from, to, want) in [
        (pt(40, 40), pt(-5, 20), rect(0, 20, 140, 120)),
        (pt(140, 40), pt(130, 35), rect(40, 35, 130, 120)),
        (pt(40, 120), pt(45, 130), rect(45, 40, 140, 130)),
        (pt(140, 120), pt(56, 56), rect(40, 40, 56, 56)),
        (pt(140, 120), pt(55, 56), rect(40, 40, 140, 120)),
        (pt(90, 80), pt(65, 90), rect(15, 50, 115, 130)),
    ] {
        let mut s = ready();
        s.region = rect(40, 40, 140, 120);
        s.press(&[], from, false, 1.);
        s.motion(&[], to);
        s.release(to, false);
        assert_eq!(s.region, want);
        assert!(!s.dragging());
    }
}
#[test]
fn masks_keyboard_loupe_and_snap() {
    let image = RgbaImage::from_pixel(960, 600, Rgba([255; 4]));
    assert_eq!(pixel(&image, pt(959, 599)), [255; 3]);
    assert_eq!(pixel(&image, pt(960, 599)), [17, 18, 20]);
    for shape in [Shape::Freehand, Shape::Polygon] {
        let mut s = start();
        s.choose_shape(shape);
        s.press(&[], pt(20, 30), false, 1.);
        if shape == Shape::Polygon {
            s.press(&[], pt(40, 30), true, 1.);
            s.press(&[], pt(20, 50), false, 1.);
            assert!(!s.selected && s.contour.len() == 3);
            s.press(&[], pt(20, 50), true, 1.);
        } else {
            s.motion(&[], pt(40, 30));
            s.motion(&[], pt(20, 50));
            s.release(pt(20, 50), false);
        }
        assert!(s.selected && s.locked());
        assert_eq!(s.region, rect(20, 30, 40, 50));
        let result = s.pixels(&image);
        assert_eq!(result.dimensions(), (20, 20));
        assert_eq!(result.get_pixel(1, 1)[3], 255);
        assert_eq!(result.get_pixel(19, 19).0, [0; 4]);
    }
    let mut s = Editor::new(rect(-1440, -200, 0, 700));
    let nodes = [Node {
        bounds: rect(-1320, -100, -610, 100),
        ..Default::default()
    }];
    s.motion(&nodes, pt(120, 100));
    assert_eq!(s.snap, rect(120, 100, 830, 300));
    s.motion(&nodes, pt(119, 100));
    assert_eq!(s.snap, s.screen.local());
    s.key(&nodes, "space", false, false);
    assert!(s.snap.empty());
    assert_eq!(s.key(&nodes, "c", false, false), Reply::Color);
    for (i, shape) in [Shape::Freehand, Shape::Polygon, Shape::Rectangle]
        .into_iter()
        .enumerate()
    {
        s.key(&nodes, "tab", true, false);
        assert_eq!(s.shape, shape);
        s.key(&nodes, "c", false, true);
        assert_eq!(s.color_mode, i + 1);
    }
    s.selected = true;
    s.region = rect(20, 60, 85, 135);
    for (key, kind) in ["r", "o", "a", "p", "h", "t", "n", "x", "m"]
        .into_iter()
        .zip([
            Tool::Rect,
            Tool::Ellipse,
            Tool::Arrow,
            Tool::Brush,
            Tool::Highlight,
            Tool::Text,
            Tool::Step,
            Tool::Mosaic,
            Tool::Ruler,
        ])
    {
        s.key(&nodes, key, false, false);
        assert_eq!(s.tool, kind);
        s.key(&nodes, key, false, false);
        assert_eq!(s.tool, Tool::None);
    }
    s.key(&nodes, "up", false, false);
    s.key(&nodes, "right", false, false);
    assert_eq!(s.region, rect(21, 59, 86, 134));
    assert_eq!(s.absolute(), rect(-1419, -141, -1354, -66));
    assert_eq!(s.key(&nodes, "enter", false, false), Reply::Copy);
}
#[test]
fn legacy_path_move_and_branch() {
    for kind in [Tool::Brush, Tool::Polyline] {
        let mut s = ready();
        s.tool(kind);
        s.press(&[], pt(50, 60), false, 1.);
        if kind == Tool::Brush {
            s.motion(&[], pt(80, 80));
            s.release(pt(80, 80), false);
        } else {
            s.press(&[], pt(80, 80), false, 1.);
            s.right(&[], pt(80, 80));
        }
        assert_eq!(s.annotations[0].points, [pos(10., 10.), pos(40., 30.)]);
        let snapshot = s.annotations.clone();
        let img = RgbaImage::new(100, 90);
        let before = canvas::render(&img, &s.annotations, &Default::default());
        s.tool(Tool::Select);
        s.press(&[], pt(60, 70), false, 1.);
        s.motion(&[], pt(72, 75));
        s.release(pt(72, 75), false);
        let after = canvas::render(&img, &s.annotations, &Default::default());
        assert_ne!(before, after);
        assert_eq!(before, canvas::render(&img, &snapshot, &Default::default()));
        for shift in [false, true] {
            s.key(&[], "z", true, shift);
            assert_eq!(s.annotations[0].points, [pos(22., 15.), pos(52., 35.)]);
            assert_eq!(
                after,
                canvas::render(&img, &s.annotations, &Default::default())
            );
        }
        s.target = Some(0);
        s.key(&[], "delete", false, false);
        assert!(s.annotations.is_empty());
        s.undo();
        assert_eq!(s.annotations.len(), 1);
        s.key(&[], "y", true, false);
        assert!(s.annotations.is_empty());
    }
}
#[test]
fn undo_limit_and_text_ruler_priority() {
    let mut s = ready();
    s.tool(Tool::Ruler);
    s.press(&[], pt(50, 60), false, 1.);
    s.motion(&[], pt(80, 100));
    s.release(pt(80, 100), false);
    assert!(s.annotations.is_empty());
    s.tool(Tool::Step);
    for _ in 0..25 {
        s.press(&[], pt(50, 60), false, 1.);
    }
    assert_eq!(s.annotations[24].step_number, 25);
    for _ in 0..25 {
        s.undo()
    }
    assert_eq!(s.annotations.len(), 1);
    s.tool(Tool::Text);
    for draft in ["  ", "  中英 abc  "] {
        assert_eq!(s.press(&[], pt(90, 115), false, 1.), Reply::Text);
        assert_eq!(s.key(&[], "enter", false, false), Reply::Stay);
        s.commit_text(draft);
    }
    s.redo();
    assert_eq!(s.annotations.len(), 2);
    assert_eq!(s.annotations[1].text, "中英 abc");
    assert_eq!(s.annotations[1].start, pos(50., 65.));
    assert_eq!(s.right(&[], pt(1, 1)), Reply::Stay);
    assert!(s.annotations.is_empty() && !s.selected && s.text_at.is_none());
    assert_eq!(s.right(&[], pt(1, 1)), Reply::Cancel);
}
