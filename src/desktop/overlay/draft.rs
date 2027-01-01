use super::*;
use paint::Annotation;

// Each overlay owns one immutable screen. The committed GPUI texture is
// also the source for small patches, so no second full-size copy is kept.
#[derive(Clone)]
pub(super) struct Base {
    area: Rect,
    marks: Arc<Vec<Annotation>>,
    image: Option<Arc<RenderImage>>,
    opaque: Option<bool>,
}
pub(super) struct Preview {
    base: Base,
    patch: Option<(Rect, Arc<RenderImage>)>,
}
impl Preview {
    pub fn area(&self) -> Rect {
        self.base.area
    }
    pub fn layers(&self) -> impl Iterator<Item = (Rect, &Arc<RenderImage>)> {
        self.base
            .image
            .iter()
            .map(|image| (self.area(), image))
            .chain(self.patch.iter().map(|(area, image)| (*area, image)))
    }
    pub fn replace(slot: &mut Option<Self>, next: Option<Self>, cx: &mut App) {
        if let Some(old) = std::mem::replace(slot, next) {
            for (_, image) in old.layers() {
                if slot.as_ref().and_then(|v| v.base.image.as_ref()) != Some(image) {
                    cx.drop_image(image.clone(), None);
                }
            }
        }
    }
}
impl Base {
    pub fn matching(old: Option<&Preview>, area: Rect, marks: &[Annotation]) -> Self {
        if let Some(p) = old
            && p.area() == area
            && p.base.marks.as_slice() == marks
        {
            return p.base.clone();
        }
        Self {
            area,
            marks: Arc::new(marks.to_vec()),
            image: None,
            opaque: old.and_then(|p| p.base.opaque),
        }
    }

    pub fn render(mut self, frozen: &RgbaImage, current: Option<Annotation>) -> Preview {
        let area = self.area;
        let style = Style::default();
        let mut local = None;
        if let Some(a) = current {
            let stroke = matches!(
                a.kind,
                Tool::Arrow | Tool::Brush | Tool::Highlight | Tool::Polyline
            );
            // Effects precede ink. Applying one to already drawn marks
            // would blur those marks. Translucent pixels must round once.
            let eligible = stroke
                || matches!(a.kind, Tool::Rect | Tool::Ellipse)
                || (self.marks.is_empty() && matches!(a.kind, Tool::Mosaic | Tool::Blur));
            let pad = (a.stroke_width.ceil() as i32).saturating_add(2);
            let clip = a.bounds().grow(pad).intersect(area.local());
            if eligible
                && !clip.empty()
                && area == area.intersect(Rect::image(frozen))
                && *self.opaque.get_or_insert_with(|| paint::is_opaque(frozen))
            {
                local = Some((a, stroke, clip));
            } else {
                Arc::make_mut(&mut self.marks).push(a);
                self.image = None;
            }
        }
        if !self.marks.is_empty() && self.image.is_none() {
            let pixels = if area == Rect::image(frozen) {
                paint::render(frozen, &self.marks, &style)
            } else {
                paint::render_owned(paint::crop(frozen, area), &self.marks, &style)
            };
            self.image = Some(render_image(pixels));
        }
        let patch = local.map(|(mut a, stroke, clip)| {
            let rect = clip.shift(area.start());
            let mut patch = if let Some(base) = &self.image {
                crop_texture(base, area, clip)
            } else {
                paint::crop(frozen, rect)
            };
            if stroke {
                paint::stroke(&mut patch, &a, clip.start());
            } else {
                a.translate((pt(0, 0) - clip.start()).into());
                patch = paint::render_owned(patch, &[a], &style);
            }
            (rect, render_image(patch))
        });
        Preview { base: self, patch }
    }
}

fn crop_texture(image: &RenderImage, area: Rect, clip: Rect) -> RgbaImage {
    let bgra = image
        .as_bytes(0)
        .expect("overlay texture")
        .as_chunks::<4>()
        .0;
    let stride = area.w() as usize;
    let start = clip.t as usize * stride + clip.l as usize;
    RgbaImage::from_fn(clip.w() as _, clip.h() as _, |x, y| {
        let [b, g, r, a] = bgra[start + y as usize * stride + x as usize];
        image::Rgba([r, g, b, a])
    })
}

#[cfg(test)]
impl Preview {
    fn composited(&self, source: &RgbaImage) -> RgbaImage {
        let mut pixels = source.clone();
        for (draw, texture) in self.layers() {
            for (y, bytes) in texture
                .as_bytes(0)
                .unwrap()
                .chunks_exact(draw.w() as usize * 4)
                .enumerate()
            {
                for (x, &[b, g, r, a]) in bytes.as_chunks::<4>().0.iter().enumerate() {
                    let pos = draw.start() - self.area().start();
                    pixels[(pos.x as u32 + x as u32, pos.y as u32 + y as u32)] =
                        image::Rgba([r, g, b, a]);
                }
            }
        }
        pixels
    }
}

#[cfg(test)]
#[std::prelude::v1::test]
fn local_preview_matches_a_full_selection_at_every_edge() {
    let mut screen = RgbaImage::from_fn(305, 198, |x, y| {
        image::Rgba([x as u8, (y * 5) as u8, (x * y) as u8, 255])
    });
    let area = Rect::xywh(20, 7, 263, 184);
    let source = paint::crop(&screen, area);
    for kind in [
        Tool::Rect,
        Tool::Ellipse,
        Tool::Mosaic,
        Tool::Blur,
        Tool::Brush,
        Tool::Polyline,
        Tool::Highlight,
        Tool::Arrow,
    ] {
        let mut cropped = 0;
        let mut cached = None;
        for i in 0..48 {
            let start = pt((i * 43) % 326 - 31, (i * 79) % 219 - 20).into();
            let end = pt((i * 83) % 289 - 11, (i * 13) % 204 - 13).into();
            let a = Annotation {
                kind,
                start,
                end,
                filled: i % 2 == 0,
                stroke_width: (i % 12 + 1) as f64,
                color: [227, 87, 32, 235],
                block_size: 8,
                points: vec![start, pt(139, 92).into(), end],
                ..Default::default()
            };
            let expected = paint::render(&source, std::slice::from_ref(&a), &Style::default());
            let base = Base::matching(cached.as_ref(), area, &[]);
            let frame = base.render(&screen, Some(a));
            cropped += usize::from(frame.patch.as_ref().is_some_and(|p| p.0 != area));
            assert!(frame.composited(&source) == expected, "{kind:?} sample {i}");
            cached = Some(frame);
        }
        assert!(cropped > 0, "{kind:?}");
    }
    screen.get_pixel_mut(73, 100)[3] = 80;
    let a = Annotation {
        kind: Tool::Rect,
        start: pt(3, 4).into(),
        end: pt(23, 34).into(),
        ..Default::default()
    };
    let frame = Base::matching(None, area, &[]).render(&screen, Some(a.clone()));
    assert!(frame.patch.is_none());
    assert_eq!(
        frame.composited(&source),
        paint::render(&paint::crop(&screen, area), &[a], &Style::default())
    );
}

#[cfg(test)]
#[std::prelude::v1::test]
fn effects_never_blur_committed_strokes() {
    let frozen = RgbaImage::from_pixel(100, 70, image::Rgba([44, 65, 88, 255]));
    let area = Rect::xywh(8, 6, 80, 55);
    let mark = |kind| Annotation {
        kind,
        start: paint::pos(6., 5.),
        end: paint::pos(70., 50.),
        color: [231, 12, 43, 255],
        stroke_width: 4.,
        block_size: 9,
        ..Default::default()
    };
    let marks = [mark(Tool::Mosaic), mark(Tool::Arrow)];
    let committed = Base::matching(None, area, &marks).render(&frozen, None);
    let mut cached = committed;
    for kind in [
        Tool::Rect,
        Tool::Ellipse,
        Tool::Blur,
        Tool::Spotlight,
        Tool::Magnifier,
    ] {
        let base = Base::matching(Some(&cached), area, &marks);
        let next = base.render(&frozen, Some(mark(kind)));
        let patch = matches!(kind, Tool::Rect | Tool::Ellipse);
        assert_eq!(next.patch.is_some(), patch);
        assert_eq!(cached.base.image == next.base.image, patch);
        let mut all = marks.to_vec();
        all.push(mark(kind));
        assert_eq!(
            next.composited(&paint::crop(&frozen, area)),
            paint::render(&paint::crop(&frozen, area), &all, &Style::default())
        );
        cached = next;
    }
}

#[cfg(test)]
#[std::prelude::v1::test]
fn committed_layer_survives_motion_and_cancel_but_not_undo_or_move() {
    let screen = RgbaImage::from_fn(441, 305, |x, y| {
        image::Rgba([x as u8, y as u8, (x * y) as u8, 255])
    });
    let area = Rect::xywh(12, 9, 413, 258);
    let source = paint::crop(&screen, area);
    let rect = Annotation {
        kind: Tool::Rect,
        start: pt(25, 20).into(),
        end: pt(171, 139).into(),
        filled: true,
        color: [76, 127, 201, 171],
        stroke_width: 4.,
        ..Default::default()
    };
    let marks = [
        Annotation {
            kind: Tool::Spotlight,
            ..rect.clone()
        },
        rect.clone(),
    ];
    let mut preview = Base::matching(None, area, &marks).render(&screen, None);
    let image = preview.base.image.clone().unwrap();
    for kind in [
        Tool::Arrow,
        Tool::Brush,
        Tool::Rect,
        Tool::Highlight,
        Tool::Ellipse,
        Tool::Polyline,
    ] {
        for i in 0..12 {
            let start = pt(i * 4, 58).into();
            let end = pt(i * 31 + 35, 133).into();
            let a = Annotation {
                kind,
                start,
                end,
                filled: i % 2 == 0,
                stroke_width: 2. + i as f64 * 1.5,
                points: vec![start, pt(83, 74).into(), end],
                color: [247, 27, 39, 183],
                ..Default::default()
            };
            let mut expected = marks.to_vec();
            expected.push(a.clone());
            preview = Base::matching(Some(&preview), area, &marks).render(&screen, Some(a));
            assert_eq!(preview.base.image.as_ref(), Some(&image));
            assert!(preview.patch.is_some());
            assert!(
                preview.composited(&source) == paint::render(&source, &expected, &Style::default()),
                "{kind:?} {i}"
            );
        }
    }
    preview = Base::matching(Some(&preview), area, &marks).render(&screen, None);
    assert_eq!(preview.base.image.as_ref(), Some(&image));
    assert!(preview.patch.is_none());
    assert!(
        Base::matching(Some(&preview), area, &marks[..1])
            .image
            .is_none()
    );
    assert!(
        Base::matching(Some(&preview), area.shift(pt(1, 0)), &marks)
            .image
            .is_none()
    );
}
