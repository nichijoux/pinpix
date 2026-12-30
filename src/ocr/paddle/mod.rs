//! DB text detection and six-crop recognition batches, matching PP-OCRv6 small.
mod ctc;
mod detection;

use super::{
    Recognition, models,
    ort::{Runtime, Session},
};
use crate::{geometry::Rect, pin::Word, task::Cancel};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::path::Path;

const PAD: i32 = 16;
const HEIGHT: usize = 48;
const BATCH: usize = 6;

pub(super) struct Engine {
    det: Session,
    rec: Session,
    chars: Vec<String>,
}

struct Crop {
    decoded: ctc::Decoded,
    resized: usize,
    width: usize,
    steps: usize,
}

impl Engine {
    pub fn load(dir: &Path) -> Result<Self> {
        ensure!(models::installed(dir), "PP-OCRv6 模型尚未下载");
        let runtime = Runtime::load(dir)?;
        let det = runtime
            .session(&dir.join(models::DET))
            .context("加载检测模型失败")?;
        let rec = runtime
            .session(&dir.join(models::REC))
            .context("加载识别模型失败")?;
        let raw = rec.dictionary().context("无法读取 PP-OCRv6 内置字符表")?;
        ensure!(!raw.trim().is_empty(), "PP-OCRv6 字符表为空");
        Ok(Self {
            det,
            rec,
            chars: ctc::dictionary(&raw),
        })
    }
    pub fn recognize(&self, img: &RgbaImage, cancel: &Cancel) -> Result<Recognition> {
        cancel.check()?;
        let src = detection::padded(img);
        let bounds = Rect::image(&src);
        let mut boxes = {
            let (mut input, w, h) = detection::input(&src);
            cancel.check()?;
            self.det
                .run(&mut input, [1, 3, h, w], |probs, shape| {
                    cancel.check()?;
                    let (w, h) = if shape.len() >= 4 {
                        (shape[3], shape[2])
                    } else {
                        (w, h)
                    };
                    Ok(detection::boxes(probs, w, h, bounds))
                })
                .context("PP-OCRv6 文本检测失败")?
        };
        if boxes.is_empty() {
            if bounds.w() > bounds.h() && bounds.h() <= 160 {
                boxes.push((bounds.grow(-PAD), 1.));
            } else {
                return Ok(Recognition::default());
            }
        }
        let boxes: Vec<_> = boxes.into_iter().map(|(b, _)| b).collect();
        let recs = self
            .read_boxes(&src, &boxes, cancel)
            .context("PP-OCRv6 文本识别失败")?;
        let original = Rect::image(img);
        let mut kept = vec![];
        let mut words = vec![];
        for (b, result) in boxes.into_iter().zip(recs) {
            let text = result.decoded.text.trim();
            if text.is_empty() || result.decoded.score < 0.5 {
                continue;
            }
            let line = kept.len() as i32;
            let aligned = ctc::words(
                b,
                original,
                result.resized,
                result.width,
                result.steps,
                &result.decoded.spans,
                line,
            );
            if aligned.is_empty() {
                words.push(Word {
                    text: text.into(),
                    line,
                    rect: ctc::unpad(b, original),
                });
            } else {
                words.extend(aligned)
            }
            kept.push((b, text.to_string()));
        }
        let lines = ctc::lines(kept);
        Ok(Recognition {
            text: lines.join("\n"),
            lines,
            words,
        })
    }
    fn read_boxes(&self, src: &RgbaImage, boxes: &[Rect], cancel: &Cancel) -> Result<Vec<Crop>> {
        let ratio = |i: usize| boxes[i].w() as f64 / boxes[i].h() as f64;
        let mut order: Vec<_> = (0..boxes.len()).collect();
        order.sort_by(|&a, &b| ratio(a).total_cmp(&ratio(b)));
        let mut results = Vec::with_capacity(order.len());
        let mut input = Vec::new();
        for indices in order.chunks(BATCH) {
            cancel.check()?;
            let w = ((HEIGHT as f64 * ratio(*indices.last().unwrap())).ceil() as usize)
                .clamp(320, 2048);
            let item = 3 * w * HEIGHT;
            // Keep the allocation, but clear right padding on short crops.
            input.clear();
            input.resize(indices.len() * item, 0.);
            let mut widths = [0; BATCH];
            for (slot, (&i, tensor)) in indices.iter().zip(input.chunks_exact_mut(item)).enumerate()
            {
                let b = boxes[i];
                let width = (HEIGHT * b.w() as usize)
                    .div_ceil(b.h() as usize)
                    .clamp(1, w);
                detection::bgr(src, b, tensor, width, w, HEIGHT);
                widths[slot] = width;
            }
            self.rec
                .run(&mut input, [indices.len(), 3, HEIGHT, w], |probs, shape| {
                    ensure!(
                        shape.len() == 3
                            && shape[0] == indices.len()
                            && shape[1] > 0
                            && shape[2] > 0,
                        "异常的识别输出形状: {shape:?}"
                    );
                    let (steps, classes) = (shape[1], shape[2]);
                    for ((&index, resized), data) in indices
                        .iter()
                        .zip(widths)
                        .zip(probs.chunks_exact(steps * classes))
                    {
                        cancel.check()?;
                        let decoded = ctc::decode(data, steps, classes, &self.chars);
                        results.push((
                            index,
                            Crop {
                                decoded,
                                resized,
                                width: w,
                                steps,
                            },
                        ));
                    }
                    Ok(())
                })?;
        }
        results.sort_by_key(|(i, _)| *i);
        Ok(results.into_iter().map(|(_, r)| r).collect())
    }
}
