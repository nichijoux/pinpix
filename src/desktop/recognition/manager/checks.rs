use super::*;
use std::{fs, io, path::Path, prelude::v1::test};

async fn ai_panel(cx: &AsyncApp) -> AnyWindowHandle {
    cx.update(|cx| panel::show(cx, 3));
    probe::until(cx, |cx| state(cx).panel.is_some() && state(cx).tab == 3).await;
    probe::tick(cx).await;
    cx.update(|cx| state(cx).panel.unwrap())
}
async fn finished(cx: &AsyncApp) {
    probe::until(cx, |cx| {
        let s = state(cx);
        s.local.cancel.is_none() && s.local.progress.is_none() && !s.local.removing && s.jobs.idle()
    })
    .await;
}
fn persisted(cx: &App) -> String {
    let doc: serde_json::Value =
        serde_json::from_slice(&fs::read(state(cx).paths.settings()).unwrap()).unwrap();
    doc["ocr_engine"].as_str().unwrap().into()
}
fn synthetic_install(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for file in [models::DET, models::REC, models::DLL] {
        fs::write(dir.join(file), [0; 1025])?;
    }
    fs::write(dir.join("sentinel.txt"), "keep")
}

#[test]
fn cancel_at_completion_keeps_the_selected_engine() {
    probe::run(async |cx| {
        cx.update(|cx| {
            Local::download_with(cx, |dir, stop, report| {
                synthetic_install(dir)?;
                report(Progress {
                    percent: 100.,
                    ..Default::default()
                });
                stop.cancel();
                Ok(())
            });
        });
        finished(cx).await;
        cx.update(|cx| {
            let s = state(cx);
            assert!(s.local.installed());
            assert_eq!(s.settings.ocr_engine, "system");
            assert_eq!(s.local.error, t(cx, "ai.ppocr_canceled"));
            assert!(!s.paths.settings().exists());
        });
    });
}

#[test]
fn cancel_failure_retry_and_remove_from_the_settings_panel() {
    probe::run(async |cx| {
        let h = ai_panel(cx).await;
        let root = cx.update(|cx| {
            let root = state(cx).paths.ocr();
            assert!(!state(cx).local.installed());
            assert_eq!(
                state(cx).local.detail(Language::English),
                "Not installed · ~35 MB"
            );
            Local::download_with(cx, |_, stop, report| {
                report(Progress {
                    stage: "局部进度".into(),
                    percent: 35.,
                    index: 2,
                    count: 3,
                    ..Default::default()
                });
                stop.wait(Duration::from_secs(30))?;
                anyhow::bail!("expected cancellation")
            });
            Local::download_with(cx, |_, _, _| panic!("duplicate download"));
            Local::uninstall(cx);
            assert!(!state(cx).local.removing);
            root
        });
        probe::until(cx, |cx| {
            state(cx).local.detail(Language::Chinese) == "局部进度  35%"
        })
        .await;
        cx.update(|cx| {
            assert_eq!(
                state(cx).local.detail(Language::English),
                "Downloading model…  35%"
            )
        });
        control_probe::click(cx, h, "取消").await;
        finished(cx).await;
        cx.update(|cx| {
            let s = state(cx);
            assert_eq!(s.local.error, "已取消下载");
            assert_eq!(s.settings.ocr_engine, "system");
            assert!(!s.paths.settings().exists());
            assert!(!s.local.installed());
        });
        for missing in [false, true] {
            cx.update(|cx| {
                Local::download_with(cx, move |_, _, _| {
                    if missing {
                        Ok(())
                    } else {
                        anyhow::bail!("fixture network unavailable")
                    }
                });
                assert!(state(cx).local.error.is_empty());
            });
            finished(cx).await;
            cx.update(|cx| {
                let s = state(cx);
                assert_eq!(
                    s.local.error,
                    if missing {
                        t(cx, "ai.ppocr_not_ready")
                    } else {
                        "fixture network unavailable".to_string()
                    }
                );
                assert!(s.toast.is_none());
                assert_eq!(s.settings.ocr_engine, "system");
                assert!(!s.paths.settings().exists());
            });
        }
        let (tx, rx) = async_channel::bounded(1);
        cx.update(|cx| {
            Local::download_with(cx, move |dir, stop, _| {
                rx.recv_blocking()?;
                stop.check()?;
                synthetic_install(dir)?;
                Ok(())
            });
            close(Some(h), cx);
        });
        probe::until(cx, |cx| state(cx).panel.is_none()).await;
        tx.try_send(()).unwrap();
        finished(cx).await;
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        cx.update(|cx| {
            assert_eq!(toast::contents(cx).0, t(cx, "toast.ppocr_ready"));
            assert_eq!(persisted(cx), "ppocrv6");
            assert!(
                state(cx)
                    .local
                    .detail(Language::English)
                    .starts_with("Ready · ")
            );
            assert_eq!(models::usage(&root), 3075);
        });
        let h = ai_panel(cx).await;
        let system = cx.update(|cx| t(cx, "ai.ocr_system"));
        control_probe::click(cx, h, &system).await;
        cx.update(|cx| assert_eq!(persisted(cx), "system"));
        control_probe::click(cx, h, "PP-OCRv6").await;
        cx.update(|cx| assert_eq!(persisted(cx), "ppocrv6"));
        control_probe::click(cx, h, "移除").await;
        finished(cx).await;
        cx.update(|cx| {
            assert_eq!(persisted(cx), "system");
            assert_eq!(state(cx).settings.ocr_engine, "system");
            assert!(!state(cx).local.installed());
            assert!(state(cx).local.error.is_empty());
            assert_eq!(models::usage(&root), 0);
            assert_eq!(fs::read(root.join("sentinel.txt")).unwrap(), b"keep");
        });
    });
}

#[test]
fn locked_model_does_not_report_removal_or_overwrite_selected_engine() {
    use std::os::windows::fs::OpenOptionsExt;
    probe::run(async |cx| {
        let file = cx.update(|cx| {
            let dir = state(cx).paths.ocr();
            synthetic_install(&dir).unwrap();
            Local::choose(cx, Engine::Paddle);
            let file = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(dir.join(models::REC))
                .unwrap();
            Local::uninstall(cx);
            Local::uninstall(cx);
            Local::download_with(cx, |_, _, _| panic!("download while removing"));
            assert!(state(cx).local.removing);
            assert_eq!(state(cx).local.detail(Language::English), "Removing…");
            file
        });
        finished(cx).await;
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        cx.update(|cx| {
            assert!(toast::contents(cx).0.starts_with("移除失败"));
            assert_eq!(persisted(cx), "ppocrv6");
            assert_eq!(models::usage(&state(cx).paths.ocr()), 1025);
            drop(file);
            Local::uninstall(cx);
        });
        finished(cx).await;
        cx.update(|cx| {
            assert_eq!(toast::contents(cx).0, t(cx, "toast.ppocr_removed"));
            assert_eq!(persisted(cx), "system");
            assert_eq!(models::usage(&state(cx).paths.ocr()), 0);
        });
    });
}

#[cfg(feature = "ppocr-test")]
#[test]
fn local_fixture_selection_recognition_and_unload_from_panel() {
    use windows::{Win32::System::LibraryLoader::GetModuleHandleW, core::HSTRING};
    probe::run(async |cx| {
        let panel = ai_panel(cx).await;
        let dll = cx.update(|cx| {
            Local::download_with(cx, |dir, stop, report| {
                let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/ppocr-fixture/ocr");
                fs::create_dir_all(dir)?;
                for file in [
                    models::DET,
                    models::REC,
                    models::DLL,
                    "onnxruntime_providers_shared.dll",
                ] {
                    stop.check()?;
                    fs::copy(src.join(file), dir.join(file))?;
                }
                report(Progress {
                    stage: "fixture".into(),
                    percent: 100.,
                    ..Default::default()
                });
                Ok(())
            });
            HSTRING::from(state(cx).paths.ocr().join(models::DLL).as_os_str())
        });
        finished(cx).await;
        let loaded = || unsafe { GetModuleHandleW(&dll).is_ok() };
        assert!(!loaded());
        cx.update(|cx| {
            assert_eq!(persisted(cx), "ppocrv6");
            assert_eq!(selected(cx).1, Engine::Paddle);
            let image = image::load_from_memory(include_bytes!(
                "../../../../testdata/behavior/ocr-zh-en.png"
            ))
            .unwrap()
            .to_rgba8();
            ocr(cx, Arc::new(image));
        });
        probe::until(cx, |cx| {
            cx.windows()
                .iter()
                .any(|h| *h != panel && Some(*h) != state(cx).toast)
        })
        .await;
        let (h, view) = cx.update(|cx| {
            let h = cx
                .windows()
                .into_iter()
                .find(|h| *h != panel && Some(*h) != state(cx).toast)
                .unwrap();
            (h, probe::root::<Results>(h, cx))
        });
        probe::until(cx, |cx| !view.read(cx).busy).await;
        cx.update(|cx| {
            assert_eq!(
                view.read(cx).input.read(cx).value().as_ref(),
                "截图测试 2026\nPinPix 12345"
            );
            assert!(loaded());
            close(Some(h), cx);
        });
        drop(view);
        control_probe::click(cx, panel, "移除").await;
        finished(cx).await;
        assert!(!loaded());
        cx.update(|cx| {
            assert_eq!(persisted(cx), "system");
            assert_eq!(fs::read_dir(state(cx).paths.ocr()).unwrap().count(), 0);
        });
    });
}
