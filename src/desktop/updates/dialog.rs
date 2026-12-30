//! Interactive update prompt window showing release notes, transfer progress,
//! cancellation and one-click upgrade.
use super::*;
use gpui_component::Root;
use pinpix::update::InstallMode;

pub(super) fn show(cx: &mut App) {
    if !state(cx).updates.newer || state(cx).updates.release.is_none() {
        return;
    }
    if let Some(handle) = state(cx).updates.dialog
        && handle
            .update(cx, |_, w, cx| {
                win::foreground(win::hwnd(w));
                w.activate_window();
                cx.refresh_windows();
            })
            .is_ok()
    {
        return;
    }
    let l = lang(cx);
    let title = format!("PinPix · {}", l.pick("发现新版本", "Software Update"));
    let opts = tool_options(cx, title, 500., 400., 440., 330.);
    open(opts, cx, move |w, cx| {
        edit(cx).updates.dialog = Some(w.window_handle());
        win::foreground(win::hwnd(w));
        let view = cx.new(|cx| UpdateDialog {
            focus: cx.focus_handle(),
        });
        cx.new(|cx| Root::new(view, w, cx))
    });
}

fn open_url(url: &str) {
    let url = url.trim();
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
    }
}

struct UpdateDialog {
    focus: FocusHandle,
}

impl Render for UpdateDialog {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let l = lang(cx);
        let s = &state(cx).updates;
        let Some(release) = s.release.clone() else {
            return col()
                .size_full()
                .bg(p.bg)
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child(l.pick("暂无可用更新", "No update available"));
        };
        let mode_badge = match release.asset_kind {
            InstallMode::Portable => l.pick("便携版原地升级", "Portable self-update"),
            InstallMode::Installer => l.pick("安装程序升级", "Installer update"),
        };
        let date = release
            .published
            .map(|dt| dt.format("%Y-%m-%d").to_string())
            .unwrap_or_default();
        let notes = if release.notes.trim().is_empty() {
            l.pick(
                "包含功能优化、性能提升与问题修复。",
                "Includes improvements, performance optimizations and bug fixes.",
            )
            .to_owned()
        } else {
            release.notes.clone()
        };
        let url = release.html_url.clone();
        let downloading = s.downloading;
        let checking = s.checking;
        let percent = s.percent;
        let status_text = if !s.error.is_empty() {
            s.error.clone()
        } else if !s.status.is_empty() {
            s.status.clone()
        } else {
            String::new()
        };
        let has_error = !s.error.is_empty();
        let handle = w.window_handle();

        let header = row()
            .gap(px(12.))
            .items_center()
            .child(brand(p, 40., 22.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(
                        row()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(16.))
                                    .child(l.pick("发现新版本", "Update Available")),
                            )
                            .child(tool_badge(format!("v{VERSION} → v{}", release.version), p)),
                    )
                    .child(
                        row()
                            .gap(px(8.))
                            .text_size(px(11.5))
                            .text_color(p.sub)
                            .child(mode_badge)
                            .when(!date.is_empty(), |el| {
                                el.child(div().text_color(p.muted).child(format!("· {date}")))
                            }),
                    ),
            );

        let body = col()
            .id("update-notes")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .rounded(px(14.))
            .p(px(14.))
            .gap(px(6.))
            .children(notes.lines().map(|line| {
                let text = line.trim_end().to_owned();
                if text.is_empty() {
                    div().h(px(4.)).into_any_element()
                } else {
                    div()
                        .text_size(px(12.5))
                        .line_height(px(19.))
                        .text_color(p.text)
                        .child(text)
                        .into_any_element()
                }
            }));

        let footer = row()
            .w_full()
            .justify_between()
            .items_center()
            .gap(px(8.))
            .child(div().when(!url.is_empty(), |el| {
                let link = url.clone();
                el.child(
                    button(
                        "open-release-page",
                        l.pick("浏览器查看", "View on GitHub"),
                        p,
                        false,
                    )
                    .on_click(move |_, _, _| open_url(&link)),
                )
            }))
            .child(
                row()
                    .gap(px(8.))
                    .when(downloading, |el| {
                        el.child(
                            button(
                                "cancel-update-download",
                                l.pick("取消下载", "Cancel"),
                                p,
                                false,
                            )
                            .text_color(p.danger)
                            .on_click(|_, _, cx| cancel_download(cx)),
                        )
                    })
                    .when(!downloading, |el| {
                        el.child(
                            button("later-update", l.pick("稍后提醒", "Later"), p, false)
                                .on_click(move |_, _, cx| close(Some(handle), cx)),
                        )
                        .child(
                            button("dialog-install-update", l.t("about.update_now"), p, true)
                                .when(checking, |b| b.opacity(0.6).cursor_default())
                                .on_click(|_, _, cx| install(cx)),
                        )
                    }),
            );

        col()
            .track_focus(&self.focus)
            .size_full()
            .bg(p.bg)
            .text_color(p.text)
            .p(px(20.))
            .gap(px(14.))
            .on_key_down(move |e, w, _| {
                if e.keystroke.key.as_str() == "escape" && !downloading {
                    w.remove_window();
                }
            })
            .child(header)
            .child(body)
            .when(downloading || has_error, |el| {
                el.child(
                    col()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(if has_error { p.danger } else { p.sub })
                                .truncate()
                                .child(status_text),
                        )
                        .when(downloading, |bar| {
                            bar.child(
                                div().h(px(5.)).w_full().bg(p.line).rounded_full().child(
                                    div()
                                        .h_full()
                                        .w(relative((percent / 100.).clamp(0., 1.) as f32))
                                        .rounded_full()
                                        .bg(p.accent),
                                ),
                            )
                        }),
                )
            })
            .child(footer)
    }
}
