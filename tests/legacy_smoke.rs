use image::{Rgba, RgbaImage};
use pinpix::{
    geometry::Rect,
    stitch::{Direction, Stitcher, View},
};

#[test]
fn forward_sixty_reverse_thirty_exact_rows() {
    let page = RgbaImage::from_fn(200, 400, |x, y| {
        let mut h = y.wrapping_mul(2654435761) ^ x.wrapping_mul(2246822519);
        h ^= h >> 13;
        Rgba([h as u8, (h >> 8) as u8, (h >> 16) as u8, 255])
    });
    let mut s = Stitcher::new(Direction::Vertical, true);
    for (top, height, crop) in [(0, 160, false), (60, 220, false), (30, 190, true)] {
        let result = s.add_view(View::crop(&page, Rect::xywh(0, top, 200, 160)));
        assert_eq!(result.total_h, height);
        assert_eq!(result.auto_cropped, crop);
        assert_eq!(result.appended, !crop);
        assert_eq!(s.result().unwrap().as_raw(), &page.as_raw()[..height * 800]);
    }
}
