//! Static encoders and single-consumer coalescing preview worker.
use crate::{
    canvas::{self, Annotation, Style},
    history,
};
use anyhow::{Result, ensure};
use image::{
    ExtendedColorType, ImageEncoder, RgbaImage,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use std::{io::Write, sync::Arc};

// Keep the UI order, default (first item) and file extension in sync.
macro_rules! formats {
    ($($kind:ident => ($label:literal, $ext:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub enum Format { $($kind),+ }

        impl Format {
            pub const VALUES: [Self; [$($label),+].len()] = [$(Self::$kind),+];
            pub const LABELS: [&'static str; Self::VALUES.len()] = [$($label),+];
            pub fn ext(self) -> &'static str {
                match self { $(Self::$kind => $ext,)+ }
            }
        }
        impl Default for Format {
            fn default() -> Self { Self::VALUES[0] }
        }
    };
}
pub(crate) use formats;

formats! {
    Png => ("PNG", "png"),
    Jpeg => ("JPEG", "jpg"),
    WebP => ("WebP", "webp"),
    Pdf => ("PDF", "pdf"),
}
impl Format {
    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        if s.eq_ignore_ascii_case("jpeg") {
            return Self::Jpeg;
        }
        Self::VALUES
            .into_iter()
            .find(|f| f.ext().eq_ignore_ascii_case(s))
            .unwrap_or_default()
    }
}
pub fn size_text(n: usize) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else {
        format!("{:.2} MB", n as f64 / 1048576.)
    }
}
pub fn jpeg(img: &RgbaImage, quality: i32) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    // JPEG has no alpha channel. The baseline encodes premultiplied RGB.
    let rgb: Vec<_> = canvas::rgba(img)
        .as_chunks::<4>()
        .0
        .iter()
        .map(canvas::premul)
        .collect();
    JpegEncoder::new_with_quality(&mut data, quality as u8).write_image(
        rgb.as_flattened(),
        img.width(),
        img.height(),
        ExtendedColorType::Rgb8,
    )?;
    Ok(data)
}
/// Share the same fast, adaptive RGBA encoder for history, static exports
/// and the IDAT streams of APNG frames.
pub(crate) fn write_png(img: &RgbaImage, out: &mut Vec<u8>) -> image::ImageResult<()> {
    PngEncoder::new(out).write_image(
        canvas::rgba(img),
        img.width(),
        img.height(),
        ExtendedColorType::Rgba8,
    )
}
pub fn encode(img: &RgbaImage, format: Format, quality: i32) -> Result<Vec<u8>> {
    let (w, h) = img.dimensions();
    ensure!(w > 0 && h > 0, "empty image");
    let quality = if (1..=100).contains(&quality) {
        quality
    } else {
        90
    };
    let mut bytes = Vec::new();
    match format {
        Format::Png => write_png(img, &mut bytes)?,
        Format::Jpeg => return jpeg(img, quality),
        Format::WebP => return crate::record::still(img),
        Format::Pdf => return pdf(&jpeg(img, quality)?, w, h),
    }
    Ok(bytes)
}
fn pdf(jpg: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let (x, y) = (w as f64 * 0.75, h as f64 * 0.75);
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    let mut object = |body: &str, data: Option<&[u8]>| -> std::io::Result<()> {
        offsets.push(out.len());
        writeln!(out, "{} 0 obj\n{body}", offsets.len())?;
        if let Some(buf) = data {
            writeln!(out, "stream")?;
            out.extend_from_slice(buf);
            writeln!(out, "\nendstream")?;
        }
        writeln!(out, "endobj")
    };
    object("<< /Type /Catalog /Pages 2 0 R >>", None)?;
    object("<< /Type /Pages /Kids [3 0 R] /Count 1 >>", None)?;
    object(
        &format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {x:.2} {y:.2}] /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>"
        ),
        None,
    )?;
    object(
        &format!(
            "<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
            jpg.len()
        ),
        Some(jpg),
    )?;
    let content = format!("q\n{x:.2} 0 0 {y:.2} 0 0 cm\n/Im0 Do\nQ\n");
    object(
        &format!("<< /Length {} >>", content.len()),
        Some(content.as_bytes()),
    )?;
    let start = out.len();
    writeln!(out, "xref\n0 6\n0000000000 65535 f ")?;
    for n in offsets {
        writeln!(out, "{n:010} 00000 n ")?;
    }
    writeln!(
        out,
        "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{start}\n%%EOF"
    )?;
    Ok(out)
}

#[derive(Clone)]
pub struct Source {
    pub image: Arc<RgbaImage>,
    pub marks: Arc<[Annotation]>,
}
impl Source {
    pub fn new(image: Arc<RgbaImage>, marks: &[Annotation]) -> Self {
        Self {
            image,
            marks: marks.into(),
        }
    }
    pub fn render(&self, style: &Style) -> Arc<RgbaImage> {
        if self.marks.is_empty() && style.plain() {
            self.image.clone()
        } else {
            Arc::new(canvas::render(&self.image, &self.marks, style))
        }
    }
}
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Request {
    pub style: Style,
    pub quality: i32,
    pub format: Format,
}
pub struct Output {
    pub dimensions: (u32, u32),
    pub thumb: RgbaImage,
    pub bytes: Arc<[u8]>,
    /// Copy can borrow an existing preview without extending the cache budget.
    pub rendered: std::sync::Weak<RgbaImage>,
}
pub struct Update {
    pub request: Request,
    pub result: Result<Output>,
}
pub struct Preview {
    send: async_channel::Sender<Request>,
}
impl Preview {
    pub fn new(source: Source) -> std::io::Result<(Self, async_channel::Receiver<Update>)> {
        Self::tracked(source, &crate::task::Jobs::default())
    }
    pub fn tracked(
        source: Source,
        jobs: &crate::task::Jobs,
    ) -> std::io::Result<(Self, async_channel::Receiver<Update>)> {
        let (send, work) = async_channel::bounded::<Request>(1);
        let (deliver, events) = async_channel::bounded(1);
        let stop = crate::task::Cancel::default();
        let lease = jobs.start(stop.clone());
        std::thread::Builder::new()
            .name("image-preview".into())
            .spawn(move || {
                let _lease = lease;
                let mut cached: Option<(Style, Arc<RgbaImage>)> = None;
                let mut lossless: Option<(Format, Arc<[u8]>)> = None;
                let mut thumb = None;
                while let Ok(request) = stop.block_on(work.recv()) {
                    if work.is_closed() || stop.stopped() {
                        break;
                    }
                    let image = cached
                        .take()
                        .filter(|(s, _)| s == &request.style)
                        .map(|(_, img)| img)
                        .unwrap_or_else(|| {
                            lossless = None;
                            thumb = None;
                            source.render(&request.style)
                        });
                    if Arc::ptr_eq(&source.image, &image) || image.len() <= 16 << 20 {
                        cached = Some((request.style.clone(), image.clone()))
                    }
                    if !work.is_empty() || work.is_closed() || stop.stopped() {
                        continue;
                    }
                    // PNG and VP8L ignore JPEG quality. Share the last payload
                    // for this render across duplicate or coalesced requests.
                    let format = request.format;
                    let encoded = match &lossless {
                        Some((f, bytes)) if *f == format => Ok(bytes.clone()),
                        _ => encode(&image, format, request.quality).map(Arc::<[u8]>::from),
                    };
                    if let Ok(bytes) = &encoded
                        && matches!(format, Format::Png | Format::WebP)
                        && bytes.len() <= 16 << 20
                        && cached.is_some()
                    {
                        lossless = Some((format, bytes.clone()));
                    }
                    if !work.is_empty() || work.is_closed() || stop.stopped() {
                        continue;
                    }
                    let result = encoded.map(|data| Output {
                        dimensions: image.dimensions(),
                        rendered: Arc::downgrade(&image),
                        thumb: thumb
                            .get_or_insert_with(|| history::thumbnail(&image, 460, 280))
                            .clone(),
                        bytes: data,
                    });
                    if deliver.force_send(Update { request, result }).is_err() {
                        break;
                    }
                }
            })?;
        Ok((Self { send }, events))
    }
    pub fn submit(&self, request: Request) {
        let _ = self.send.force_send(request);
    }
}
impl Drop for Preview {
    fn drop(&mut self) {
        self.send.close();
    }
}
