use super::*;
use crate::{
    http::mock::{Server, reply},
    settings::Settings,
};
use serde_json::json;

#[test]
fn repository_and_legacy_settings() {
    assert_eq!(REPO, "nichijoux/pinpix");
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("settings.json");
    fs::write(&file, r#"{"language":"zh-CN","update_repo":"custom/fork"}"#).unwrap();
    let s = Settings::load(&file, d.path().into(), None);
    assert_eq!(s.language, "zh-CN");
    assert_eq!(REPO, "nichijoux/pinpix");
    assert_eq!(API, "https://api.github.com");
}

#[derive(Deserialize)]
struct Case {
    assets: Vec<String>,
    pick: isize,
}
#[test]
fn prefer_installer_then_portable_for_both_architectures() {
    for (arch, other, bare) in [("amd64", "arm64", 1), ("arm64", "amd64", 0)] {
        let mut cases: Vec<Case> =
            serde_json::from_str(include_str!("../../testdata/behavior/releases.json")).unwrap();
        assert_eq!(cases.len(), 8);
        cases.push(Case {
            assets: vec!["setup.exe".into(), "PinPix.exe".into()],
            pick: bare,
        });
        for case in cases {
            let assets = case
                .assets
                .into_iter()
                .enumerate()
                .map(|(i, name)| {
                    json!({
                        "name":name.replace("$ARCH",arch).replace("$OTHER",other),
                        "size":123+i,"browser_download_url":format!("https://example.invalid/{i}")
                    })
                })
                .collect::<Vec<_>>();
            let body=json!({"tag_name":"v1.2.0","name":"Title","body":"  notes \n",
                "html_url":"https://example.invalid/release","published_at":"2025-01-02T03:04:05Z","assets":assets}).to_string();
            let server = Server::new(move |_, _| reply(200, &body));
            let c = fetch(&server.url(), "", "v1.1.1", arch, &Cancel::default()).unwrap();
            let requests = server.requests();
            assert_eq!(requests.len(), 1);
            let head = requests[0].head.to_ascii_lowercase();
            assert!(head.starts_with("get /repos/nichijoux/pinpix/releases/latest http/"));
            assert!(head.contains("accept: application/vnd.github+json"));
            assert!(head.contains("user-agent: pinpix-updater/1.1.1"));
            assert!(c.newer && c.checked_at > SystemTime::UNIX_EPOCH);
            assert_eq!(c.current, "1.1.1");
            let r = c.release.unwrap();
            assert_eq!(
                [r.tag, r.version, r.title, r.notes, r.html_url],
                [
                    "v1.2.0",
                    "1.2.0",
                    "Title",
                    "notes",
                    "https://example.invalid/release"
                ]
            );
            assert_eq!(
                r.published.unwrap().to_rfc3339(),
                "2025-01-02T03:04:05+00:00"
            );
            if case.pick < 0 {
                assert!(r.asset.name.is_empty() && r.asset.url.is_empty() && r.asset.size == 0);
                assert!(
                    download(
                        &r.asset,
                        tempfile::tempdir().unwrap().path(),
                        &Cancel::default(),
                        |_| {}
                    )
                    .is_err()
                );
            } else {
                let expected = &assets[case.pick as usize];
                assert_eq!(r.asset.name, expected["name"]);
                assert_eq!(r.asset.url, expected["browser_download_url"]);
                assert_eq!(r.asset.size, expected["size"]);
            }
        }
    }
}
#[test]
fn release_status_and_lexical_suffix() {
    for (a, b, sign) in [
        (" v1.2 ", "1.2.0", 0),
        ("v1.10.0", "1.9.99", 1),
        ("1.2.0-rc.1", "1.2.0", -1),
        ("1.2.0-beta.10", "1.2.0-beta.2", -1),
        ("1.0.0.4", "1", 0),
        ("1.bad.2", "1.0.2", 0),
    ] {
        assert_eq!(compare(a, b) as i32, sign);
        assert_eq!(compare(b, a) as i32, -sign);
    }
    for (status, body, fail, current, release) in [
        (404, "", "", "v1.1.1", false),
        (429, "", "HTTP 429", "", false),
        (200, "{", "解析更新信息失败", "", false),
        (200, r#"{"tag_name":" v "}"#, "", "1.1.1", false),
        (200, r#"{"tag_name":"v1.1.1"}"#, "", "1.1.1", true),
        (200, r#"{"tag_name":"v1.1.0"}"#, "", "1.1.1", true),
    ] {
        let server = Server::new(move |_, _| reply(status, body));
        let res = fetch(
            &server.url(),
            " /nichijoux/pinpix/ ",
            "v1.1.1",
            ARCH,
            &Cancel::default(),
        );
        if fail.is_empty() {
            let res = res.unwrap();
            assert!(!res.newer);
            assert_eq!(res.release.is_some(), release);
            assert_eq!(res.current, current);
        } else {
            assert!(res.unwrap_err().to_string().contains(fail));
        }
    }
    let server = Server::new(|_, _| reply(200, &" ".repeat(BODY_LIMIT + 1)));
    assert!(fetch(&server.url(), "invalid", VERSION, ARCH, &Cancel::default()).is_err());
    assert_eq!(server.requests().len(), 0);
    assert!(fetch(&server.url(), REPO, VERSION, ARCH, &Cancel::default()).is_err());
}

#[test]
fn selected_directory_progress_and_cancellation() {
    let server = Server::new(|i, _| {
        if i == 0 {
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n9\r\nsynthetic\r\n0\r\n\r\n".to_vec()
        } else {
            reply(200, "installer payload")
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("data/updates");
    let mut a = Asset {
        name: String::new(),
        size: 9,
        url: server.url(),
    };
    let stop = Cancel::default();
    let mut got = Progress::default();
    let path = download(&a, &cache, &stop, |p| got = p).unwrap();
    assert_eq!(path, cache.join("PinPix-update.exe"));
    assert_eq!((got.percent, got.received, got.total), (100., 9, 9));
    stop.cancel();
    assert_eq!(
        download(&a, &cache, &stop, |_| panic!())
            .unwrap_err()
            .to_string(),
        "cancelled"
    );
    assert_eq!(server.requests().len(), 1);
    assert!(
        server.requests()[0]
            .head
            .to_ascii_lowercase()
            .contains("user-agent: pinpix-updater\r\n")
    );
    assert_eq!(fs::read(&path).unwrap(), b"synthetic");
    fs::remove_file(path).unwrap();
    a.name = "PinPix-setup.exe".into();
    let path = download(&a, &cache, &Cancel::default(), |p| got = p).unwrap();
    assert_eq!(path, cache.join("PinPix-setup.exe"));
    assert_eq!(got.total, 17);
    assert_eq!(fs::read(&path).unwrap(), b"installer payload");
    assert_eq!(fs::read_dir(&cache).unwrap().count(), 1);
}
#[test]
fn invalid_names_and_interrupted_transfer() {
    let server = Server::new(|i, _| {
        if i == 0 {
            b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\ntruncated"
                .to_vec()
        } else {
            reply(503, "offline")
        }
    });
    let d = tempfile::tempdir().unwrap();
    let mut a = Asset {
        name: "".into(),
        size: 1000,
        url: server.url(),
    };
    for name in [
        "../escape.exe",
        r"..\escape.exe",
        "C:escape.exe",
        "/escape.exe",
        ".",
        "..",
        "CON.exe",
        "nuL.exe",
        "com1.exe",
        "test.exe.",
    ] {
        a.name = name.into();
        let e = download(&a, d.path(), &Cancel::default(), |_| panic!()).unwrap_err();
        assert!(e.to_string().contains("filename"), "{e}");
    }
    assert!(server.requests().is_empty());
    a.name = "PinPix.exe".into();
    for i in 0..2 {
        let err = download(&a, d.path(), &Cancel::default(), |p| {
            assert!(p.percent < 100.)
        })
        .unwrap_err();
        if i == 1 {
            assert!(err.to_string().contains("HTTP 503"));
        }
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
    }
}
#[test]
fn cancel_during_body_removes_only_partial() {
    use std::{io::Read, net::TcpListener, thread};
    let d = tempfile::tempdir().unwrap();
    let dest = d.path().join("old.exe");
    fs::write(&dest, "valid").unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let a = Asset {
        name: "old.exe".into(),
        size: 100,
        url: format!("http://{}", listener.local_addr().unwrap()),
    };
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let worker = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = vec![0; 1024];
        assert!(socket.read(&mut request).unwrap() > 0);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc")
            .unwrap();
        thread::sleep(Duration::from_millis(120));
        socket.write_all(b"xyz").unwrap();
        stop.wait(Duration::from_secs(3)).unwrap_err();
    });
    let err = download(&a, d.path(), &cancel, |p| {
        assert_eq!(p.received, 6);
        assert_eq!(p.total, 100);
        assert_eq!(p.percent, 6.);
        assert!(
            fs::read_dir(d.path())
                .unwrap()
                .any(|e| e.unwrap().path().extension().unwrap() == "part")
        );
        cancel.cancel();
    })
    .unwrap_err();
    assert_eq!(err.to_string(), "cancelled");
    worker.join().unwrap();
    assert_eq!(fs::read(dest).unwrap(), b"valid");
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
}

#[test]
fn portable_mode_prefers_portable_asset_and_extracts_checksum() {
    let body = json!({
        "tag_name": "v1.3.0",
        "name": "PinPix v1.3.0",
        "body": "- 便携版原地更新\n- 支持 SHA256 校验",
        "html_url": "https://example.invalid/releases/v1.3.0",
        "assets": [
            {"name": "pinpix-setup-1.3.0-amd64.exe", "size": 500, "browser_download_url": "https://example.invalid/setup.exe"},
            {"name": "PinPix-1.3.0-windows-amd64-portable.exe", "size": 400, "browser_download_url": "https://example.invalid/portable.exe"},
            {"name": "PinPix.exe", "size": 400, "browser_download_url": "https://example.invalid/PinPix.exe"},
            {"name": "SHA256SUMS.txt", "size": 128, "browser_download_url": "https://example.invalid/SHA256SUMS.txt"}
        ]
    })
    .to_string();
    let server = Server::new(move |_, _| reply(200, &body));
    let portable = fetch_for(
        &server.url(),
        REPO,
        "1.1.1",
        "amd64",
        InstallMode::Portable,
        &Cancel::default(),
    )
    .unwrap();
    let pr = portable.release.unwrap();
    assert_eq!(pr.asset.name, "PinPix-1.3.0-windows-amd64-portable.exe");
    assert_eq!(pr.asset_kind, InstallMode::Portable);
    assert_eq!(pr.checksum.as_ref().unwrap().name, "SHA256SUMS.txt");

    let installer = fetch_for(
        &server.url(),
        REPO,
        "1.1.1",
        "amd64",
        InstallMode::Installer,
        &Cancel::default(),
    )
    .unwrap();
    let ir = installer.release.unwrap();
    assert_eq!(ir.asset.name, "pinpix-setup-1.3.0-amd64.exe");
    assert_eq!(ir.asset_kind, InstallMode::Installer);
    assert_eq!(ir.checksum.as_ref().unwrap().name, "SHA256SUMS.txt");
}

#[test]
fn sha256_verification_accepts_valid_and_rejects_tampered_or_missing() {
    let payload = b"pinpix-portable-release-binary";
    let digest = format!("{:x}", Sha256::digest(payload));
    let good_manifest = format!(
        "0000000000000000000000000000000000000000000000000000000000000000  other.exe\n{digest}  PinPix-1.3.0-windows-amd64-portable.exe\n"
    );
    let bad_manifest = format!(
        "{}  PinPix-1.3.0-windows-amd64-portable.exe\n",
        "f".repeat(64)
    );
    let missing_manifest = format!("{digest}  other.exe\n");
    assert_eq!(
        parse_sha256sums(&good_manifest, "pinpix-1.3.0-windows-amd64-portable.exe").as_deref(),
        Some(digest.as_str())
    );
    assert!(
        parse_sha256sums(&missing_manifest, "PinPix-1.3.0-windows-amd64-portable.exe").is_none()
    );

    let manifest_len = good_manifest.len() as u64;
    let server = Server::new(move |i, _| match i {
        0 | 2 | 4 => reply(200, std::str::from_utf8(payload).unwrap()),
        1 => reply(200, &good_manifest),
        3 => reply(200, &bad_manifest),
        _ => reply(200, &missing_manifest),
    });
    let dir = tempfile::tempdir().unwrap();
    let asset = Asset {
        name: "PinPix-1.3.0-windows-amd64-portable.exe".into(),
        size: payload.len() as u64,
        url: format!("{}/portable.exe", server.url()),
    };
    let checksum = Asset {
        name: "SHA256SUMS.txt".into(),
        size: manifest_len,
        url: format!("{}/SHA256SUMS.txt", server.url()),
    };
    let ok_path = download_verified(
        &asset,
        Some(&checksum),
        dir.path(),
        &Cancel::default(),
        |_| {},
    )
    .unwrap();
    assert_eq!(fs::read(&ok_path).unwrap(), payload);
    fs::remove_file(&ok_path).unwrap();

    let tampered = download_verified(
        &asset,
        Some(&checksum),
        dir.path(),
        &Cancel::default(),
        |_| {},
    )
    .unwrap_err();
    assert!(tampered.to_string().contains("SHA-256"), "{tampered}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

    let missing = download_verified(
        &asset,
        Some(&checksum),
        dir.path(),
        &Cancel::default(),
        |_| {},
    )
    .unwrap_err();
    assert!(missing.to_string().contains("SHA256SUMS.txt"), "{missing}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn apply_mode_detection_args_and_safe_replace() {
    use std::ffi::OsString;

    let d = tempfile::tempdir().unwrap();
    let portable_dir = d.path().join("portable");
    let installed_dir = d.path().join("installed");
    fs::create_dir_all(&portable_dir).unwrap();
    fs::create_dir_all(&installed_dir).unwrap();
    let p_exe = portable_dir.join("PinPix.exe");
    let i_exe = installed_dir.join("PinPix.exe");
    fs::write(&p_exe, b"old-portable").unwrap();
    fs::write(&i_exe, b"old-installed").unwrap();

    assert_eq!(apply::detect_mode_with(&p_exe, None), InstallMode::Portable);
    assert_eq!(
        apply::detect_mode_with(&i_exe, Some(&installed_dir)),
        InstallMode::Installer
    );
    fs::write(portable_dir.join("uninstall.exe"), b"uninst").unwrap();
    assert_eq!(
        apply::detect_mode_with(&p_exe, None),
        InstallMode::Installer
    );

    assert_eq!(
        apply::parse_args([
            OsString::from("PinPix.exe"),
            OsString::from(apply::APPLY_FLAG),
            OsString::from("4242"),
            OsString::from(r"C:\Tools\PinPix.exe"),
        ]),
        Action::Apply {
            pid: 4242,
            target: PathBuf::from(r"C:\Tools\PinPix.exe"),
        }
    );
    assert_eq!(
        apply::parse_args([
            OsString::from("PinPix.exe"),
            OsString::from(apply::CLEANUP_FLAG),
            OsString::from(r"C:\tmp\new.exe"),
            OsString::from(r"C:\Tools\PinPix.exe.bak"),
        ]),
        Action::Cleanup {
            staged: PathBuf::from(r"C:\tmp\new.exe"),
            backup: PathBuf::from(r"C:\Tools\PinPix.exe.bak"),
        }
    );
    assert_eq!(
        apply::parse_args([OsString::from("PinPix.exe")]),
        Action::None
    );

    let staged = d.path().join("new-version.exe");
    fs::write(&staged, b"new-portable-binary").unwrap();
    let backup = apply::replace_executable(&staged, &p_exe).unwrap();
    assert_eq!(fs::read(&p_exe).unwrap(), b"new-portable-binary");
    assert_eq!(fs::read(&backup).unwrap(), b"old-portable");
    assert!(apply::replace_executable(&p_exe, &p_exe).is_err());
}
