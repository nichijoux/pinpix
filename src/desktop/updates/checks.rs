use super::*;
use std::{
    prelude::v1::test,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

fn result(available: bool, present: bool) -> Check {
    let ver = if available { "1.2.0" } else { VERSION };
    Check {
        current: VERSION.into(),
        newer: available,
        checked_at: SystemTime::now(),
        release: present.then(|| Release {
            version: ver.into(),
            asset: Asset {
                name: "setup.exe".into(),
                url: "https://example.invalid/setup.exe".into(),
                size: 9,
            },
            ..Default::default()
        }),
    }
}
async fn respond(cx: &AsyncApp, silent: bool, res: anyhow::Result<Check>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = async_channel::bounded(1);
    cx.update(|cx| {
        for _ in 0..2 {
            let count = calls.clone();
            let rx = rx.clone();
            check_with(cx, silent, move |_| {
                count.fetch_add(1, Ordering::AcqRel);
                rx.recv_blocking().unwrap()
            })
        }
        let s = &state(cx).updates;
        assert!(s.checking && !s.downloading && s.error.is_empty());
        assert_eq!(s.status, "正在检查最新版本...");
    });
    probe::until(cx, |_| calls.load(Ordering::Acquire) >= 1).await;
    tx.try_send(res).unwrap();
    probe::until(cx, |cx| !state(cx).updates.checking).await;
    assert_eq!(calls.load(Ordering::Acquire), 1);
}

#[test]
fn silent_manual_and_failed_check_preserve_last_offer() {
    probe::run(async |cx| {
        assert_eq!((STARTUP_MS, INTERVAL_MS), (5000, 43_200_000));
        cx.update(|cx| from_tray(cx));
        probe::until(cx, |cx| state(cx).panel.is_some() && state(cx).tab == 4).await;
        respond(cx, true, Ok(result(false, false))).await;
        cx.update(|cx| {
            let s = &state(cx).updates;
            assert!(!s.newer && s.checked_at.is_some() && s.release.is_none());
            assert_eq!(s.latest, VERSION);
            assert_eq!(s.status, "当前已是最新版本");
            assert!(state(cx).toast.is_none());
        });
        respond(cx, false, Ok(result(false, true))).await;
        probe::until(cx, |cx| state(cx).toast.is_some()).await;
        let window = cx.update(|cx| {
            assert_eq!(
                toast::contents(cx).0,
                format!("当前已是最新版本 v{VERSION}")
            );
            assert_eq!(state(cx).toast_id, 1);
            state(cx).toast.unwrap().window_id()
        });
        respond(cx, true, Ok(result(true, true))).await;
        let offer = cx.update(|cx| {
            assert_eq!(
                toast::contents(cx).0,
                "发现新版本 v1.2.0，可在「关于」中下载升级"
            );
            assert_eq!(state(cx).toast.unwrap().window_id(), window);
            assert_eq!(state(cx).toast_id, 2);
            let s = &state(cx).updates;
            assert!(s.newer);
            assert_eq!(s.latest, "1.2.0");
            assert_eq!(s.tray_label(Language::Chinese), "更新至 v1.2.0…");
            assert_eq!(s.status, "发现新版本 v1.2.0");
            s.release.clone().unwrap()
        });
        respond(cx, false, Err(anyhow::anyhow!("GitHub API 返回 HTTP 429"))).await;
        cx.update(|cx| {
            let s = &state(cx).updates;
            assert!(s.newer && s.checked_at.is_none() && s.status.is_empty());
            assert!(s.error.contains("429"));
            assert!(Arc::ptr_eq(&offer, s.release.as_ref().unwrap()));
            assert_eq!(state(cx).toast_id, 2);
            edit(cx).lang = Language::English;
            cx.refresh_windows();
        });
        probe::tick(cx).await;
    });
}

#[test]
fn installer_intent_only_after_complete_transfer_and_quit_only_on_success() {
    probe::run(async |cx| {
        let count = Arc::new(AtomicUsize::new(0));
        let quits = Arc::new(AtomicUsize::new(0));
        respond(cx, true, Ok(result(true, true))).await;
        for stage in 0..3 {
            let (tx, rx) = async_channel::bounded(1);
            let launch = count.clone();
            let did_quit = quits.clone();
            cx.update(|cx| {
                let expected = state(cx).paths.updates().join("setup.exe");
                install_with(
                    cx,
                    move |a, dir, cancel, report| {
                        cancel.check()?;
                        assert_eq!(a.name, "setup.exe");
                        assert_eq!(dir.join(&a.name), expected);
                        report(Progress {
                            percent: 33.,
                            received: 3,
                            total: 9,
                            speed_bps: 0,
                        });
                        rx.recv_blocking().unwrap();
                        if stage == 0 {
                            anyhow::bail!("connection dropped");
                        }
                        report(Progress {
                            percent: 100.,
                            received: 9,
                            total: 9,
                            speed_bps: 1024,
                        });
                        Ok(expected)
                    },
                    move |path| {
                        assert_eq!(path.file_name().unwrap(), "setup.exe");
                        assert!(!path.exists());
                        launch.fetch_add(1, Ordering::AcqRel);
                        if stage == 1 {
                            anyhow::bail!("blocked");
                        }
                        Ok(())
                    },
                    move |_| {
                        did_quit.fetch_add(1, Ordering::AcqRel);
                    },
                );
                install_with(cx, |_, _, _, _| panic!(), |_| panic!(), |_| panic!());
                check_with(cx, false, |_| panic!());
                assert!(!state(cx).updates.checking);
            });
            probe::until(cx, |cx| {
                let s = &state(cx).updates;
                s.downloading && s.percent == 33. && s.status.contains("setup.exe (33%)")
            })
            .await;
            let sent = Instant::now();
            tx.try_send(()).unwrap();
            probe::until(cx, |cx| !state(cx).updates.active()).await;
            cx.update(|cx| {
                let s = &state(cx).updates;
                if stage == 0 {
                    assert!(s.error.contains("dropped") && s.downloaded.is_none());
                } else {
                    assert_eq!(s.percent, 100.);
                    assert!(s.downloaded.as_ref().unwrap().ends_with("setup.exe"));
                    if stage == 1 {
                        assert!(s.error.contains("blocked"));
                    } else {
                        assert!(s.error.is_empty());
                    }
                }
            });
            assert_eq!(count.load(Ordering::Acquire), stage);
            assert_eq!(quits.load(Ordering::Acquire), 0);
            if stage == 2 {
                probe::until(cx, |_| quits.load(Ordering::Acquire) == 1).await;
                assert!(sent.elapsed() >= Duration::from_millis(795));
            }
        }
    })
}

#[test]
fn cancel_download_resets_state_and_dialog_lifecycle_is_clean() {
    probe::run(async |cx| {
        let mut offer = result(true, true);
        offer.release.as_mut().unwrap().notes = "- 修复问题\n- 优化便携版原地升级".into();
        offer.release.as_mut().unwrap().asset_kind = InstallMode::Portable;
        respond(cx, false, Ok(offer)).await;

        cx.update(show_dialog);
        probe::until(cx, |cx| state(cx).updates.dialog.is_some()).await;
        probe::tick(cx).await;

        let (started_tx, started_rx) = async_channel::bounded(1);
        cx.update(|cx| {
            install_with(
                cx,
                move |_, _, cancel, report| {
                    report(Progress {
                        percent: 25.,
                        received: 2 << 20,
                        total: 8 << 20,
                        speed_bps: 1 << 20,
                    });
                    let _ = started_tx.try_send(());
                    cancel.wait(Duration::from_secs(5))?;
                    anyhow::bail!("unexpected completion")
                },
                |_| panic!("cancelled download must not launch"),
                |_| panic!("cancelled download must not quit"),
            );
        });
        let _ = started_rx.recv().await;
        probe::until(cx, |cx| {
            let s = &state(cx).updates;
            s.downloading && s.speed_bps == (1 << 20) && s.status.contains("/s")
        })
        .await;

        cx.update(cancel_download);
        probe::until(cx, |cx| !state(cx).updates.downloading).await;
        cx.update(|cx| {
            let s = &state(cx).updates;
            assert!(s.error.is_empty());
            assert!(s.newer);
            assert!(s.download_cancel.is_none());
            assert_eq!(s.percent, 0.);
            let h = s.dialog.unwrap();
            h.update(cx, |_, w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
                w.remove_window();
            })
            .unwrap();
        });
        probe::until(cx, |cx| state(cx).updates.dialog.is_none()).await;
    });
}
