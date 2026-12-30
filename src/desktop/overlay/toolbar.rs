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
pub(super) const BAR_WIDTH: f32 = 724.;
const OPTION_WIDTH: f32 = 84.;

fn bar(p: Palette) -> Div {
    row()
        .occlude()
        .flex_shrink_0()
        .rounded(px(18.))
        .bg(p.toolbar)
        .border_1()
        .border_color(p.toolbar_line)
        .shadow_lg()
        .gap(px(3.))
        .px(px(8.))
        .h(px(40.))
        .text_size(px(12.))
        .text_color(p.text)
}
impl Overlay {
    pub(super) fn shapes(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let mut line = bar(p)
            .w(px(236.))
            .h(px(34.))
            .rounded_full()
            .px(px(5.))
            .justify_center();
        for (shape, key, name) in [
            (Shape::Rectangle, "ov.shape_rect", "scan"),
            (Shape::Freehand, "ov.shape_free", "lasso"),
            (Shape::Polygon, "ov.shape_poly", "pentagon"),
        ] {
            let active = self.editor.shape == shape;
            let fg = if active { p.toolbar_text } else { p.sub };
            let label = t(cx, key);
            line = line.child(
                row()
                    .id(key)
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .tab_stop(true)
                    .cursor_pointer()
                    .h(px(24.))
                    .rounded_full()
                    .px(px(9.))
                    .gap(px(5.))
                    .text_size(px(11.5))
                    .text_color(fg)
                    .when(active, |d| {
                        d.bg(p.toolbar_active).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |d| d.hover(move |v| v.bg(p.toolbar_hover)))
                    .child(icon(name, fg, 12.5))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editor.choose_shape(shape);
                        this.desk.remember(&this.editor);
                        cx.notify()
                    })),
            );
        }
        row()
            .absolute()
            .top(px(18.))
            .w_full()
            .justify_center()
            .child(popover("shapes", line, -6.))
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
                let render = self.finish(cx);
                run_background(cx, render, move |cx, img| vision::show(cx, img, task))
            }
            Action::Undo => self.editor.undo(),
            Action::Redo => self.editor.redo(),
            Action::Copy => self.copy(cx),
            Action::Ocr | Action::Scan => {
                let render = self.finish(cx);
                let done = if a == Action::Ocr {
                    recognition::ocr
                } else {
                    recognition::scan
                };
                run_background(cx, render, done);
            }
            Action::Mosaic => self.auto_mosaic(cx),
            Action::Scroll => self.launch(Mode::Scroll, cx),
            Action::Record => self.launch(Mode::Record, cx),
            Action::Pin => {
                let origin = self.editor.absolute().start();
                let render = self.finish(cx);
                pins::capture_rendered(cx, render, origin, "屏幕贴图".into());
            }
            Action::Export => {
                let source = self.selection();
                let marks = std::mem::take(&mut self.editor.annotations);
                dismiss(cx);
                run_background(
                    cx,
                    move || source.pixels(),
                    move |cx, base| preview::show(cx, base, &marks),
                );
            }
            Action::Cancel => dismiss(cx),
        }
        self.focus.focus(w, cx);
        cx.notify()
    }
    fn actions(
        &self,
        values: &[(Action, &str, &'static str)],
        option_width: Option<f32>,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let mut line = bar(p).when(option_width.is_some(), |el| {
            el.h(px(36.)).rounded(px(16.)).gap(px(4.))
        });
        for (idx, &(a, name, key)) in values.iter().enumerate() {
            if idx > 0 && matches!(a, Action::Scroll | Action::Undo) {
                line = line.child(div().mx(px(2.)).w(px(1.)).h(px(16.)).bg(p.toolbar_line));
            }
            let active = match a {
                Action::Mark(t) => self.editor.tool == t,
                Action::More => self.more,
                Action::Ai => self.ai_open,
                _ => false,
            };
            let label = t(cx, key);
            let done = a == Action::Copy;
            let fg = if done {
                rgb(0xffffff)
            } else if active {
                p.toolbar_text
            } else {
                p.text
            };
            let item = row()
                .id(key)
                .role(Role::Button)
                .aria_label(label.clone())
                .tab_stop(true)
                .cursor_pointer()
                .justify_center()
                .flex_shrink_0()
                .rounded(px(7.))
                .size(px(28.))
                .gap(px(4.))
                .text_color(fg)
                .text_size(px(11.5))
                .whitespace_nowrap()
                .when(active, |d| d.bg(p.toolbar_active))
                .when(!active && !done, |d| {
                    d.hover(move |v| v.bg(p.toolbar_hover))
                })
                .when(done, |d| {
                    d.w(px(70.))
                        .h(px(26.))
                        .bg(p.accent)
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .hover(|d| d.opacity(0.9))
                })
                .when_some(option_width, |d, width| d.w(px(width)).h(px(26.)))
                .focus_visible(move |d| d.border_1().border_color(p.accent))
                .active(|d| d.opacity(0.75))
                .child(icon(
                    name,
                    if self.ai_open && option_width.is_some() {
                        p.accent
                    } else {
                        fg
                    },
                    if done || option_width.is_some() {
                        13.5
                    } else {
                        15.
                    },
                ))
                .when(done || option_width.is_some(), |d| {
                    d.child(div().truncate().child(label))
                })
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
            line = line.child(item);
        }
        line
    }
    fn ink(&self, p: Palette, cx: &Context<Self>) -> Div {
        let mut line = bar(p).h(px(34.)).rounded(px(17.)).gap(px(8.)).px(px(10.));
        for (i, n) in [2, 4, 7].into_iter().enumerate() {
            line = line.child(
                row()
                    .id(("width", i))
                    .size(px(22.))
                    .justify_center()
                    .cursor_pointer()
                    .rounded_full()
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
                    .size(px(18.))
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
        let space = (width - 24.).max(1.);
        // Reserve space for the Done label and the two dividers on wrapped rows.
        let max_items = (((space - 73.) / 31.).floor().max(1.) as usize).min(PRIMARY.len());
        let row_width = BAR_WIDTH.min(space);
        let x =
            (e.region.r as f32 / scale - row_width).clamp(12., (width - row_width - 12.).max(12.));
        let show_ink = !matches!(e.tool, Tool::None | Tool::Ruler | Tool::Select);
        let rows = PRIMARY.len().div_ceil(max_items);
        let extra = if self.more {
            EXTRA
        } else if self.ai_open {
            VISION
        } else {
            &[]
        };
        let option_width = if lang(cx) == Language::English {
            102.
        } else {
            OPTION_WIDTH
        };
        let per_row = (((row_width - 14.) / (option_width + 4.)).floor() as usize).max(1);
        let sub_rows = if extra.is_empty() {
            usize::from(show_ink)
        } else {
            extra.len().div_ceil(per_row)
        };
        let main_h = rows as f32 * 46. - 6.;
        let sub_h = sub_rows as f32 * 42.;
        let below = e.region.b as f32 / scale + 10.;
        let above = below + main_h + sub_h.max(52.) > height;
        let y = if above {
            // Keep the size badge (28 px) visible between the toolbar and selection.
            let start = e.region.t as f32 / scale - main_h - 36.;
            if start - sub_h >= 12. {
                start
            } else {
                (height - main_h - 12.).max(sub_h)
            }
        } else {
            below
        };
        let mut group = col()
            .absolute()
            .left(px(x))
            .top(px(if above { y - sub_h } else { y }))
            .gap(px(6.))
            .items_start()
            .w(px(row_width));
        let mut main = col().gap(px(6.)).items_start();
        for chunk in PRIMARY.chunks(max_items) {
            main = main.child(self.actions(chunk, None, p, cx));
        }
        let offset = if above { 6. } else { -6. };
        let main = popover("overlay-primary", main, offset);
        if sub_rows == 0 {
            return group.child(main);
        }
        let mut sub = col().gap(px(6.)).items_start();
        if extra.is_empty() {
            sub = sub.child(self.ink(p, cx));
        } else {
            if self.ai_open {
                sub = sub.ml(px((row_width
                    - 14.
                    - (option_width + 4.) * extra.len() as f32)
                    .clamp(0., 200.)));
            }
            for chunk in extra.chunks(per_row) {
                sub = sub.child(self.actions(chunk, Some(option_width), p, cx));
            }
        }
        let id = if self.ai_open {
            "overlay-ai"
        } else if self.more {
            "overlay-more"
        } else {
            "overlay-ink"
        };
        let sub = popover(id, sub, offset);
        if above {
            group = group.child(sub).child(main);
        } else {
            group = group.child(main).child(sub);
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
        let source = self.selection();
        let keywords = state(cx).settings.redact_keywords.clone();
        let stop = pinpix::task::Cancel::default();
        self.mosaic = Some(stop.clone());
        let job = background(cx, Some(stop.clone()), async move {
            stop.check()?;
            recognize(&source.pixels(), &stop)
                .map(|words| pinpix::redact::regions(&words, &keywords))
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
