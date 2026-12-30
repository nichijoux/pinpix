use super::*;
use paint::Annotation;

// Each overlay owns one immutable frozen screen. Keep a composed base only
// during a drawing gesture, and only for tools painted after all effects.
pub(super) struct Base {
    area: Rect,
    marks: Vec<Annotation>,
    pixels: Option<RgbaImage>,
}
impl Base {
    pub fn matching(old: Option<Self>, area: Rect, marks: &[Annotation]) -> Self {
        old.filter(|v| v.area == area && v.marks == marks)
            .unwrap_or_else(|| Self {
                area,
                marks: marks.to_vec(),
                pixels: None,
            })
    }

    pub fn render(
        mut self,
        frozen: &RgbaImage,
        current: Option<Annotation>,
    ) -> (RgbaImage, Option<Self>) {
        let style = Style::default();
        let area = self.area;
        let compose = |marks: &[Annotation]| {
            if area == Rect::image(frozen) {
                paint::render(frozen, marks, &style)
            } else {
                paint::render_owned(paint::crop(frozen, area), marks, &style)
            }
        };
        if let Some(a) = &current
            && !self.marks.is_empty()
            && matches!(
                a.kind,
                Tool::Rect
                    | Tool::Ellipse
                    | Tool::Arrow
                    | Tool::Brush
                    | Tool::Polyline
                    | Tool::Highlight
                    | Tool::Step
                    | Tool::Text
            )
        {
            if self.pixels.is_none() {
                let base = compose(&self.marks);
                // Re-premultiplication of translucent pixels would round twice.
                if base.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
                    self.pixels = Some(base);
                }
            }
            if let Some(base) = &self.pixels {
                let image = paint::render(base, std::slice::from_ref(a), &style);
                return (image, Some(self));
            }
        }
        self.marks.extend(current);
        (compose(&self.marks), None)
    }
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
    let mut cached = None;
    for kind in [
        Tool::Rect,
        Tool::Ellipse,
        Tool::Blur,
        Tool::Spotlight,
        Tool::Magnifier,
    ] {
        let base = Base::matching(cached, area, &marks);
        let (image, next) = base.render(&frozen, Some(mark(kind)));
        assert_eq!(next.is_some(), matches!(kind, Tool::Rect | Tool::Ellipse));
        let mut all = marks.to_vec();
        all.push(mark(kind));
        assert_eq!(
            image,
            paint::render(&paint::crop(&frozen, area), &all, &Style::default())
        );
        cached = next;
    }
}
