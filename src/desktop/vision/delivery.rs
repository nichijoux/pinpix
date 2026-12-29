//! Local HTTP, UI Automation labels, editable GPUI results, simulated file
//! selection, and actual exports to a new synthetic captures directory.
use super::*;
use control_probe::{click, pick};
use mock::{Server, reply};
use std::{fs, io::Read, prelude::v1::test};

fn part(bytes: &[u8], file: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name(file).unwrap().read_to_string(&mut xml).unwrap();
    roxmltree::Document::parse(&xml).unwrap();
    xml
}
async fn window(cx: &AsyncApp, task: Vision) -> (AnyWindowHandle, Entity<Analysis>) {
    cx.update(|cx| show(cx, Arc::new(RgbaImage::new(96, 48)), task));
    probe::until(cx, |cx| cx.windows().len() == 1).await;
    let (h, v) = cx.update(|cx| {
        let h = cx.windows()[0];
        (h, probe::root::<Analysis>(h, cx))
    });
    probe::until(cx, |cx| !v.read(cx).loading).await;
    (h, v)
}

#[test]
fn edited_results_reach_all_document_buttons_after_an_http_retry() {
    probe::run(async |cx| {
        let server = Server::new(|i, r| {
            assert!(r.head.starts_with("POST /chat/completions "));
            if i == 0 {
                reply(429, "unavailable")
            } else {
                reply(200, r#"{"choices":[{"message":{"content":"initial"}}]}"#)
            }
        });
        let root = cx.update(|cx| {
            let s = &mut edit(cx).settings;
            s.active_mut().config.base_url = server.url();
            s.repair();
            state(cx).paths.captures()
        });
        for (kind, text, formats) in [
            (
                Vision::Document,
                "# Edited & 修改\nA < B",
                [
                    ("导出 Word", Format::Docx),
                    ("导出 Markdown", Format::Markdown),
                ],
            ),
            (
                Vision::Table,
                "|编号|A,B|\n|---|---|\n|003|中文|",
                [("导出 Excel", Format::Xlsx), ("导出 CSV", Format::Csv)],
            ),
        ] {
            let (h, v) = window(cx, kind).await;
            if kind == Vision::Document {
                cx.update(|cx| assert!(v.read(cx).error.contains("429")));
                click(cx, h, "配置 AI").await;
                probe::until(cx, |cx| state(cx).panel.is_some() && state(cx).tab == 3).await;
                cx.update(|cx| close(state(cx).panel, cx));
                probe::until(cx, |cx| state(cx).panel.is_none()).await;
                click(cx, h, "重试").await;
                probe::until(cx, |cx| !v.read(cx).loading && v.read(cx).error.is_empty()).await;
            }
            cx.update(|cx| {
                let field = v.read(cx).result.clone();
                assert_eq!(field.read(cx).value().as_ref(), "initial");
                h.update(cx, |_, w, cx| {
                    field.update(cx, |f, cx| f.set_value(text, w, cx));
                })
                .unwrap();
            });
            for (label, format) in formats {
                let path = root.join(format!("成果.{}", format.extension()));
                pick(
                    cx,
                    h,
                    label,
                    "export.save_title",
                    format.extension(),
                    Some(format.filename()),
                    Some(&path),
                )
                .await;
                probe::until(cx, |cx| state(cx).toast.is_some() && state(cx).jobs.idle()).await;
                let contents = fs::read(&path).unwrap();
                match format {
                    Format::Markdown => assert_eq!(contents, text.as_bytes()),
                    Format::Csv => {
                        assert_eq!(contents, "\u{feff}编号,\"A,B\"\n003,中文\n".as_bytes())
                    }
                    Format::Docx => {
                        let xml = part(&contents, "word/document.xml");
                        assert!(xml.contains("Edited &amp; 修改") && xml.contains("A &lt; B"));
                    }
                    Format::Xlsx => {
                        let xml = part(&contents, "xl/worksheets/sheet1.xml");
                        assert!(
                            xml.contains("003") && xml.contains("中文") && !xml.contains("---")
                        );
                    }
                }
                cx.update(|cx| {
                    assert!(cx.windows().contains(&h));
                    assert_eq!(v.read(cx).result.read(cx).value().as_ref(), text);
                    assert!(toast::contents(cx).0.contains("成果."));
                    close(state(cx).toast, cx)
                });
                probe::until(cx, |cx| state(cx).toast.is_none()).await;
            }
            cx.update(|cx| close(Some(h), cx));
            drop(v);
            probe::until(cx, |cx| cx.windows().is_empty()).await;
        }
        assert_eq!(server.requests().len(), 3);
        assert_eq!(fs::read_dir(root).unwrap().count(), 4);
    });
}
