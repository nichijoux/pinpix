use super::{Payload, Rect, Transform, capture::Monitor};

// MyGo ranks displays by overlap, then by distance. min_by_key preserves
// the system's display order for equal keys.
fn rank(window: Rect, display: Rect) -> (i64, i64) {
    let overlap = window.intersect(display);
    let dx = (i64::from(overlap.l) - i64::from(overlap.r)).max(0);
    let dy = (i64::from(overlap.t) - i64::from(overlap.b)).max(0);
    (-overlap.area(), dx * dx + dy * dy)
}

// Round halves towards +infinity, including offsets on negative displays.
fn scaled(value: i32, num: i32, den: i32) -> i32 {
    ((i64::from(value) * i64::from(num) + i64::from(den / 2)).div_euclid(i64::from(den))) as i32
}

/// Only the initial non-image card rectangle is in DIPs. Image origins
/// (including restored ones) and all live window positions are pixels.
pub(super) fn opening_bounds(card: &Payload, state: Transform, displays: &[Monitor]) -> Rect {
    let bounds = card.bounds(state, false, 1.);
    if card.image().is_some() {
        return bounds;
    }
    let dpi = |d: &Monitor| ((d.scale * 96.).round() as i32).max(1);
    let Some(min_dpi) = displays.iter().map(dpi).min() else {
        return bounds;
    };

    // MyGo anchors each display at its origin in the lowest-DPI space,
    // then uses that display's DPI for local offsets and dimensions.
    displays
        .iter()
        .enumerate()
        .map(|(index, display)| {
            let screen = display.bounds;
            let scale = dpi(display);
            let x = scaled(screen.l, 96, min_dpi);
            let y = scaled(screen.t, 96, min_dpi);
            let logical = Rect::xywh(
                x,
                y,
                scaled(screen.w(), 96, scale),
                scaled(screen.h(), 96, scale),
            );
            let pixels = Rect::xywh(
                screen.l + scaled(bounds.l - x, scale, 96),
                screen.t + scaled(bounds.t - y, scale, 96),
                scaled(bounds.w(), scale, 96),
                scaled(bounds.h(), scale, 96),
            );
            // Prefer the display that still owns the converted window. If none
            // match, keep the best logical overlap, just as for the old NewWindow.
            let owner = displays
                .iter()
                .enumerate()
                .min_by_key(|(_, m)| rank(pixels, m.bounds));
            let matches = owner.is_some_and(|(i, _)| i == index);
            ((!matches, rank(bounds, logical)), pixels)
        })
        .min_by_key(|(key, _)| *key)
        .map_or(bounds, |(_, pixels)| pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pinpix::{geometry::pt, pin::Restore};
    use std::sync::Arc;

    fn display(bounds: Rect, scale: f32) -> Monitor {
        Monitor {
            id: 1,
            name: String::new(),
            bounds,
            work: bounds,
            primary: bounds.start() == pt(0, 0),
            scale,
        }
    }

    #[test]
    fn initial_and_reopened_cards_use_current_dpi_even_after_a_move() {
        let dir = tempfile::tempdir().unwrap();
        let mut closed = Restore::default();
        let screen = Rect::xywh(0, 0, 2560, 1440);
        for (card, positions) in [
            (
                Payload::Text("PinPix".into()),
                [
                    (160, 140, 320, 110),
                    (200, 175, 400, 138),
                    (240, 210, 480, 165),
                    (320, 280, 640, 220),
                ],
            ),
            (
                Payload::Color([18, 52, 86]),
                [
                    (180, 160, 248, 196),
                    (225, 200, 310, 245),
                    (270, 240, 372, 294),
                    (360, 320, 496, 392),
                ],
            ),
            (
                Payload::File("sample.png".into()),
                [
                    (180, 180, 264, 84),
                    (225, 225, 330, 105),
                    (270, 270, 396, 126),
                    (360, 360, 528, 168),
                ],
            ),
        ] {
            for (scale, (x, y, w, h)) in [1., 1.25, 1.5, 2.].into_iter().zip(positions) {
                let monitors = [display(screen, scale)];
                let expected = Rect::xywh(x, y, w, h);
                assert_eq!(opening_bounds(&card, card.initial(), &monitors), expected);
                let mut moved = card.initial();
                moved.position = pt(725, 410);
                assert_eq!(card.bounds(moved, true, scale).start(), moved.position);
                closed.push(card.clone(), moved, dir.path()).unwrap();
                let (item, state) = closed.pop().unwrap().unwrap();
                assert_eq!(opening_bounds(&item, state, &monitors), expected);
            }
        }
    }

    #[test]
    fn mixed_dpi_uses_window_overlap_and_keeps_image_pixels() {
        let screens = [
            display(Rect::xywh(0, 0, 260, 1024), 1.),
            display(Rect::xywh(260, -50, 1920, 1080), 1.5),
        ];
        // More of the 320 DIP text card is on the right display even
        // though the top left corner still belongs to the first one.
        let card = Payload::Text("PinPix".into());
        assert_eq!(
            opening_bounds(&card, card.initial(), &screens),
            Rect::xywh(110, 235, 480, 165)
        );
        let image = Payload::Image {
            base: Arc::new(image::RgbaImage::new(31, 17)),
            original: None,
        };
        let moved = Transform {
            position: pt(-420, 98),
            ..image.initial()
        };
        let mut closed = Restore::default();
        let dir = tempfile::tempdir().unwrap();
        closed.push(image, moved, dir.path()).unwrap();
        let (item, state) = closed.pop().unwrap().unwrap();
        assert_eq!(
            opening_bounds(&item, state, &screens),
            Rect::xywh(-420, 98, 31, 17)
        );
    }
}
