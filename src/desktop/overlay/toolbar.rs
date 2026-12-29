use super::view::rgb24;
use super::*;
use pinpix::ai::Vision;
use pinpix::editor::SWATCHES;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Mark(Tool),
    More,
    Ocr,
    Scroll,
    Record,
    Ai,
    Vision(Vision),
    Scan,
    Mosaic,
    Undo,
    Redo,
    Export,
    Pin,
    Copy,
    Cancel,
}
pub(super) const PRIMARY: &[(Action, &str, &str)] = &[
    (Action::Mark(Tool::Rect), "square", "ov.tool_rect"),
    (Action::Mark(Tool::Ellipse), "circle", "ov.tool_ellipse"),
    (Action::Mark(Tool::Arrow), "move-up-right", "ov.tool_arrow"),
    (Action::Mark(Tool::Brush), "pencil", "ov.tool_brush"),
    (
        Action::Mark(Tool::Highlight),
        "highlighter",
        "ov.tool_highlight",
    ),
    (Action::Mark(Tool::Text), "type", "ov.tool_text"),
    (Action::Mark(Tool::Step), "list-ordered", "ov.tool_step"),
    (Action::Mark(Tool::Mosaic), "grid-3x3", "ov.tool_mosaic"),
    (Action::Mosaic, "scan-eye", "ov.tool_automosaic"),
    (Action::More, "ellipsis", "ov.tool_more"),
    (Action::Scroll, "arrow-down-to-line", "ov.switch_scroll"),
    (Action::Record, "video", "ov.switch_record"),
    (Action::Ocr, "scan-text", "ov.local_ocr"),
    (Action::Scan, "scan-qr-code", "ov.scan_qrcode"),
    (Action::Ai, "sparkles", "ov.ai_suite"),
    (Action::Undo, "undo-2", "ov.undo"),
    (Action::Redo, "redo-2", "ov.redo"),
    (Action::Pin, "pin", "ov.pin"),
    (Action::Export, "save", "ov.export"),
    (Action::Copy, "check", "ov.done"),
    (Action::Cancel, "x", "ov.cancel"),
];
const EXTRA: &[(Action, &str, &str)] = &[
    (
        Action::Mark(Tool::Select),
        "mouse-pointer-2",
        "ov.more_select",
    ),
    (Action::Mark(Tool::Spotlight), "focus", "ov.more_spotlight"),
    (
        Action::Mark(Tool::Polyline),
        "waypoints",
        "ov.more_polyline",
    ),
    (
        Action::Mark(Tool::Magnifier),
        "zoom-in",
        "ov.more_magnifier",
    ),
    (Action::Mark(Tool::Watermark), "stamp", "ov.more_watermark"),
    (Action::Mark(Tool::Blur), "droplets", "ov.more_blur"),
    (Action::Mark(Tool::Erase), "eraser", "ov.more_eraser"),
    (Action::Mark(Tool::Ruler), "ruler", "ov.more_ruler"),
];
const VISION: &[(Action, &str, &str)] = &[
    (
        Action::Vision(Vision::Translate),
        "languages",
        "ov.ai_translate",
    ),
    (
        Action::Vision(Vision::Document),
        "file-text",
        "ov.ai_document",
    ),
    (Action::Vision(Vision::Table), "table", "ov.ai_table"),
    (Action::Vision(Vision::Formula), "sigma", "ov.ai_formula"),
    (Action::Scan, "scan-barcode", "ov.ai_barcode"),
];
fn bar(p: Palette) -> Div {
    row()
        .occlude()
        .rounded(px(15.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .shadow_lg()
        .gap(px(2.))
        .p(px(5.))
        .text_size(px(12.))
        .text_color(p.text)
}
impl Overlay {
    pub(super) fn shapes(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut line = bar(p);
        for (shape, key) in [
            (Shape::Rectangle, "ov.shape_rect"),
            (Shape::Freehand, "ov.shape_free"),
            (Shape::Polygon, "ov.shape_poly"),
        ] {
            line = line.child(
                button(key, t(cx, key), p, self.editor.shape == shape).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.editor.choose_shape(shape);
                        this.desk.remember(&this.editor);
                        cx.notify()
                    },
                )),
            );
        }
        row()
            .absolute()
            .top(px(18.))
            .w_full()
            .justify_center()
            .child(line)
    }
    fn action(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        if !state(cx).capture.matches(self.id) {
            return;
        }
        self.commit_text(a != Action::Cancel, w, cx);
        let opened = self.more;
        let ai_open = self.ai_open;
        self.ai_open = false;
        self.more = false;
        match a {
            Action::Mark(Tool::Watermark) => {
                self.editor.watermark(&state(cx).settings.watermark_text);
                let msg = t(cx, "toast.watermark_added");
                toast::show(cx, msg);
            }
            Action::Mark(tool) => self.editor.tool(tool),
            Action::More => self.more = !opened,
            Action::Ai => self.ai_open = !ai_open,
            Action::Vision(task) => {
                let img = Arc::new(self.finished(cx));
                dismiss(cx);
                vision::show(cx, img, task)
            }
            Action::Undo => self.editor.undo(),
            Action::Redo => self.editor.redo(),
            Action::Copy => self.copy(cx),
            Action::Ocr | Action::Scan => {
                let image = Arc::new(self.finished(cx));
                dismiss(cx);
                if a == Action::Ocr {
                    recognition::ocr(cx, image)
                } else {
                    recognition::scan(cx, image)
                }
            }
            Action::Mosaic => self.auto_mosaic(cx),
            Action::Scroll => self.launch(Mode::Scroll, cx),
            Action::Record => self.launch(Mode::Record, cx),
            Action::Pin => {
                let image = Arc::new(self.finished(cx));
                let origin = self.editor.absolute().start();
                let title = "屏幕贴图".to_owned();
                dismiss(cx);
                pins::captured(cx, image, origin, title)
            }
            Action::Export => {
                let base = Arc::new(self.editor.pixels(&self.frame.rgba));
                dismiss(cx);
                preview::show(cx, base, &self.editor.annotations);
            }
            Action::Cancel => dismiss(cx),
        }
        self.focus.focus(w, cx);
        cx.notify()
    }
    fn actions(
        &self,
        values: &[(Action, &str, &'static str)],
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let mut line = bar(p);
        for &(a, name, key) in values {
            let active = match a {
                Action::Mark(t) => self.editor.tool == t,
                Action::More => self.more,
                Action::Ai => self.ai_open,
                _ => false,
            };
            let label = t(cx, key);
            let item = icon_button(key, name, label, p, active)
                .tooltip(move |w, cx| {
                    gpui_component::tooltip::Tooltip::new(t(
                        cx,
                        if a == Action::Copy {
                            "ov.copy_tip"
                        } else {
                            key
                        },
                    ))
                    .build(w, cx)
                })
                .on_click(cx.listener(move |this, _, w, cx| this.action(a, w, cx)));
            line = line.child(item.when(a == Action::Copy, |el| el.bg(p.soft)));
        }
        line
    }
    fn ink(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mut line = bar(p);
        for (i, n) in [2, 4, 7].into_iter().enumerate() {
            line = line.child(
                row()
                    .id(("width", i))
                    .size(px(23.))
                    .justify_center()
                    .cursor_pointer()
                    .rounded(px(6.))
                    .when(self.editor.width == n as f64, |el| el.bg(p.soft))
                    .aria_label(lang(cx).format("ov.stroke_weight", &[&(n as f64)]))
                    .child(div().size(px(n as f32 + 2.)).rounded_full().bg(p.text))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editor.width = n as f64;
                        this.editor.block = 2 * n + 6;
                        cx.notify();
                    })),
            );
        }
        for (i, c) in SWATCHES.into_iter().enumerate() {
            line = line.child(
                div()
                    .id(("ink", i))
                    .size(px(19.))
                    .rounded_full()
                    .cursor_pointer()
                    .bg(rgb24([c[0], c[1], c[2]]))
                    .border_1()
                    .border_color(p.line)
                    .aria_label(t(cx, "ov.color_swatch"))
                    .when(c == self.editor.ink, |el| {
                        el.border_2().border_color(p.accent)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editor.set_ink(c);
                        cx.notify()
                    })),
            );
        }
        if matches!(self.editor.tool, Tool::Rect | Tool::Ellipse) {
            line = line.child(
                button(
                    "fill",
                    t(
                        cx,
                        if self.editor.filled {
                            "ov.filled"
                        } else {
                            "ov.stroked"
                        },
                    ),
                    p,
                    false,
                )
                .h(px(24.))
                .aria_label(t(cx, "ov.fill_toggle"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.editor.filled = !this.editor.filled;
                    cx.notify()
                })),
            );
        }
        line
    }
    pub(super) fn tools(&self, scale: f32, p: Palette, cx: &mut Context<Self>) -> Div {
        let e = &self.editor;
        let width = e.screen.w() as f32 / scale;
        let height = e.screen.h() as f32 / scale;
        let max_items = ((width - 28.) / 32.).floor().max(1.) as usize;
        let row_width = (max_items.min(PRIMARY.len()) as f32 * 32. + 12.)
            .max(360.)
            .min(width - 10.);
        let x = (e.region.r as f32 / scale - row_width).clamp(5., (width - row_width - 5.).max(5.));
        let show_ink = !matches!(e.tool, Tool::None | Tool::Ruler | Tool::Select);
        let rows = PRIMARY.len().div_ceil(max_items);
        let extra = if self.more {
            EXTRA
        } else if self.ai_open {
            VISION
        } else {
            &[]
        };
        let sub_rows = if !extra.is_empty() {
            extra.len().div_ceil(max_items)
        } else {
            usize::from(show_ink)
        };
        let total = (rows + sub_rows) as f32 * 48.;
        let y = e.region.b as f32 / scale + 10.;
        let y = if y + total <= height {
            y
        } else {
            (e.region.t as f32 / scale - total - 10.).max(
                (height - total - 8.)
                    .min(e.region.b as f32 / scale - total - 10.)
                    .max(5.),
            )
        };
        let mut group = col()
            .absolute()
            .left(px(x))
            .top(px(y))
            .gap(px(5.))
            .items_end()
            .w(px(row_width));
        for chunk in PRIMARY.chunks(max_items) {
            group = group.child(self.actions(chunk, p, cx));
        }
        if !extra.is_empty() {
            for chunk in extra.chunks(max_items) {
                group = group.child(self.actions(chunk, p, cx));
            }
        } else if show_ink {
            group = group.child(self.ink(p, cx))
        }
        group
    }
}

impl Overlay {
    fn auto_mosaic(&mut self, cx: &mut Context<Self>) {
        let (service, engine) = recognition::selected(cx);
        self.mosaic_with(cx, move |image, cancel| {
            service
                .recognize(engine, image, cancel)
                .map(|result| result.words)
        });
    }

    fn mosaic_with(
        &mut self,
        cx: &mut Context<Self>,
        recognize: impl FnOnce(&Arc<RgbaImage>, &Cancel) -> anyhow::Result<Vec<pinpix::pin::Word>>
        + Send
        + 'static,
    ) {
        if self.mosaic.is_some() {
            return;
        }
        let region = self.editor.region;
        let shape = self.editor.shape;
        let contour = self.editor.contour.clone();
        let source = Arc::new(self.editor.pixels(&self.frame.rgba));
        let keywords = state(cx).settings.redact_keywords.clone();
        let stop = pinpix::task::Cancel::default();
        self.mosaic = Some(stop.clone());
        let job = background(cx, Some(stop.clone()), async move {
            recognize(&source, &stop).map(|words| pinpix::redact::regions(&words, &keywords))
        });
        cx.spawn(async move |weak, cx| {
            let result = job.await;
            let _ = weak.update(cx, move |this, cx| {
                this.mosaic = None;
                if !cx.has_global::<Desktop>()
                    || !state(cx).capture.matches(this.id)
                    || !this.editor.selected
                    || this.editor.region != region
                    || this.editor.shape != shape
                    || this.editor.contour != contour
                {
                    return;
                }
                let l = lang(cx);
                let msg = match result {
                    Err(e) => format!(
                        "{} {e}",
                        l.pick("自动打码需要本地 OCR", "Auto mosaic needs local OCR")
                    ),
                    Ok(hits) if hits.is_empty() => l.t("toast.no_sensitive"),
                    Ok(hits) => {
                        this.editor.append(hits.iter().map(|hit| hit.annotation()));
                        l.format("toast.redacted_count", &[&hits.len()])
                    }
                };
                toast::show(cx, msg);
                cx.notify();
            });
        })
        .detach()
    }
}

#[cfg(all(test, feature = "winrt-test"))]
#[test]
fn local_auto_mosaic_batch() {
    probe::run(async |cx| {
        cx.update(|cx| {
            let s = edit(cx);
            let id = s.capture.begin().unwrap();
            s.settings.redact_keywords = "2026;12345".into();
            s.settings.ocr_engine = "ppocrv6".into();
            assert!(!s.local.installed());
            let mut m = capture::monitors().into_iter().find(|m| m.primary).unwrap();
            let mut img = RgbaImage::from_pixel(960, 620, image::Rgba([255; 4]));
            m.bounds = Rect::xywh(m.bounds.l, m.bounds.t, 960, 620);
            image::imageops::replace(&mut img, &probe::printed(), 40, 80);
            present(cx, id, vec![Frozen::new(m, img)], vec![], pt(100, 120));
        });
        probe::until(cx, |cx| !state(cx).capture.windows.is_empty()).await;
        let view = cx.update(|cx| {
            let v = probe::root::<Overlay>(state(cx).capture.windows[0], cx);
            v.update(cx, |this, cx| {
                this.editor.region = Rect::xywh(40, 80, 560, 200);
                this.editor.selected = true;
                this.editor.annotations.push(paint::Annotation {
                    kind: Tool::Rect,
                    color: [0, 0, 0, 255],
                    filled: true,
                    end: paint::pos(560., 200.),
                    ..Default::default()
                });
                this.auto_mosaic(cx);
                assert!(this.mosaic.is_some());
            });
            v
        });
        probe::until(cx, |cx| view.read(cx).mosaic.is_none()).await;
        cx.update(|cx| {
            view.update(cx, |this, cx| {
                let e = &mut this.editor;
                assert_eq!(e.annotations.len(), 3);
                for (a, p) in e.annotations[1..].iter().zip([pt(324, 61), pt(297, 143)]) {
                    assert_eq!(a.kind, Tool::Mosaic);
                    assert_eq!(a.block_size, 10);
                    assert!(a.area().contains(p));
                }
                e.undo();
                assert_eq!(e.annotations.len(), 1);
                assert_eq!(e.annotations[0].kind, Tool::Rect);
                e.redo();
                assert_eq!(e.annotations.len(), 3);
                edit(cx).settings.redact_keywords = "nonexistent".into();
                this.auto_mosaic(cx);
            })
        });
        probe::until(cx, |cx| view.read(cx).mosaic.is_none()).await;
        let stopped = cx.update(|cx| {
            view.update(cx, |this, cx| {
                assert_eq!(this.editor.annotations.len(), 3);
                this.auto_mosaic(cx);
                let stop = this.mosaic.clone().unwrap();
                dismiss(cx);
                stop
            })
        });
        drop(view);
        probe::until(cx, |cx| !state(cx).capture.active && stopped.stopped()).await;
    })
}

#[cfg(all(test, feature = "winrt-test"))]
use std::prelude::v1::test;

#[cfg(test)]
mod interactions;
#[cfg(test)]
mod mosaic;
