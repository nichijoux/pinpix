//! Offscreen readback from GPUI's D3D11 render target. The source scene is
//! synthetic and never reads back any part of the interactive desktop.
use super::*;

pub(super) fn readback(label: &str, w: &mut Window, cx: &mut App) -> RgbaImage {
    w.refresh();
    w.draw(cx).clear(cx);
    let frame = w.render_to_image().unwrap();
    assert_eq!(frame.width() as i32, win::client(win::hwnd(w)).unwrap().w());
    assert_eq!(
        frame.height() as i32,
        win::client(win::hwnd(w)).unwrap().h()
    );
    if std::env::var_os("PINPIX_SAVE_SYNTHETIC_VIEWS").is_some() {
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("synthetic-views");
        std::fs::create_dir_all(&out).unwrap();
        frame.save(out.join(format!("{label}.png"))).unwrap();
    }
    frame
}
