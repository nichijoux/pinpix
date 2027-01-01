//! Clipboard operations commit in input order. Only the final publication
//! needs the host HWND. The clipboard is never held open over an await.
use super::*;
use anyhow::{Result, ensure};
use clipboard::PreparedWrite;
use history::{CaptureStamp, PreparedCopy};

pub(super) fn enqueue(cx: &mut App, action: impl AsyncFnOnce(&mut AsyncApp) + 'static) {
    in_order(cx, |s| &mut s.clipboard_tail, action);
}

struct Delivery {
    data: Option<PreparedWrite>,
    record: Option<(PreparedCopy, CaptureStamp)>,
}
impl Delivery {
    async fn publish(mut self, cx: &AsyncApp) -> Result<()> {
        if let Some(data) = &mut self.data {
            for attempt in 0..=10 {
                let sent = cx.update(|cx| {
                    ensure!(cx.has_global::<Desktop>(), "application closed");
                    data.try_publish(state(cx).host.hwnd)
                })?;
                if sent {
                    break;
                }
                ensure!(attempt < 10, "clipboard busy");
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
            }
        }
        if let Some((copy, stamp)) = self.record {
            update_live(cx, |cx| {
                copy.record_delivery(&mut edit(cx).history, Some(stamp));
                panel::refresh_home(cx);
            });
        }
        Ok(())
    }
}

fn write(
    cx: &mut App,
    message: String,
    prepare: impl FnOnce(bool) -> Result<Delivery> + Send + 'static,
) {
    let native = state(cx).system_integration;
    enqueue(cx, async move |cx| {
        let job = cx.update(|cx| background(cx, None, async move { prepare(native) }));
        let result = match job.await {
            Ok(copy) => copy.publish(cx).await,
            Err(e) => Err(e),
        };
        update_live(cx, |cx| {
            let message = match result {
                Ok(()) => message,
                Err(e) => lang(cx).format("toast.copy_failed", &[&e]),
            };
            toast::show(cx, message);
        });
    });
}

pub(super) fn copy_image(cx: &mut App, image: Arc<RgbaImage>, title: Option<String>) {
    render(cx, title, move || image);
}

pub(super) fn render(
    cx: &mut App,
    title: Option<String>,
    render: impl FnOnce() -> Arc<RgbaImage> + Send + 'static,
) {
    let stamp = title.as_ref().map(|_| edit(cx).history.reserve());
    write(cx, t(cx, "toast.copied"), move |native| {
        let copy = PreparedCopy::new(render(), title)?;
        let (image, png) = copy.data();
        let data = native
            .then(|| PreparedWrite::image(image, png))
            .transpose()?;
        Ok(Delivery {
            data,
            record: stamp.map(|stamp| (copy, stamp)),
        })
    });
}

pub(super) fn entry(cx: &mut App, entry: &history::Entry) {
    let entry = entry.clone();
    encoded(cx, move || Ok((Arc::new(entry.decode()?), entry.png)));
}

/// A matching PNG can go straight to the clipboard. Its RGBA pixels
/// still supply CF_DIB for applications without PNG support.
pub(super) fn snapshot(
    cx: &mut App,
    png: Option<history::Png>,
    pixels: impl FnOnce() -> Arc<RgbaImage> + Send + 'static,
) {
    if let Some(png) = png {
        encoded(cx, move || Ok((pixels(), png)));
    } else {
        render(cx, None, pixels);
    }
}
fn encoded(
    cx: &mut App,
    load: impl FnOnce() -> image::ImageResult<(Arc<RgbaImage>, history::Png)> + Send + 'static,
) {
    write(cx, t(cx, "toast.copied"), move |native| {
        let (image, png) = load()?;
        let data = native
            .then(|| PreparedWrite::image(&image, &png))
            .transpose()?;
        Ok(Delivery { data, record: None })
    });
}

pub(super) fn copy_text(cx: &mut App, text: impl Into<String> + Send + 'static) {
    copy_with_message(cx, text, t(cx, "toast.copied_text"))
}
pub(super) fn copy_color(cx: &mut App, value: &str) {
    copy_with_message(
        cx,
        value.to_owned(),
        lang(cx).format("toast.copied_color", &[&value]),
    )
}
pub(super) fn copy_with_message(
    cx: &mut App,
    text: impl Into<String> + Send + 'static,
    message: String,
) {
    write(cx, message, move |native| {
        let text = text.into();
        let data = native.then(|| PreparedWrite::text(&text)).transpose()?;
        Ok(Delivery { data, record: None })
    });
}
