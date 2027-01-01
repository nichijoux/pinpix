use super::*;
use crate::{
    http::mock::{Server, reply},
    settings::Settings,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::Write;

#[test]
fn repository_and_legacy_settings() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("settings.json");
    fs::write(&file, r#"{"language":"zh-CN","update_repo":"custom/fork"}"#).unwrap();
    let s = Settings::load(&file, d.path().into(), None);
    assert_eq!(s.language, "zh-CN");
    assert_eq!(REPO, "nichijoux/pinpix");
    assert_eq!(WEB, "https://github.com");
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
            let names = case
                .assets
                .into_iter()
                .map(|name| name.replace("$ARCH", arch).replace("$OTHER", other))
                .collect::<Vec<_>>();
            let assets = names
                .iter()
                .enumerate()
                .map(|(i, name)| Asset {
                    name: name.clone(),
                    size: 123 + i as u64,
                    url: format!("https://example.invalid/{i}"),
                })
                .collect();
            let (asset, _) = select_for(assets, "1.2.0", arch, InstallMode::Installer);
            if let Ok(i) = usize::try_from(case.pick) {
                assert_eq!(asset.name, names[i]);
                assert_eq!(asset.url, format!("https://example.invalid/{i}"));
                assert_eq!(asset.size, 123 + i as u64);
            } else {
                assert!(asset.name.is_empty() && asset.url.is_empty() && asset.size == 0);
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
    let web = Server::new(|_, _| reply(503, ""));
    let mode = InstallMode::Installer;
    let cancel = Cancel::default();
    let check = |api: &str| fetch(&web.url(), api, "v1.1.1", ARCH, mode, &cancel);
    for (status, body, fail) in [
        (404, "", ""),
        (429, "", "HTTP 429"),
        (200, "{", "解析更新信息失败"),
        (200, r#"{"tag_name":" v "}"#, ""),
        (200, r#"{"tag_name":"v1.1.1"}"#, ""),
        (200, r#"{"tag_name":"v1.1.0"}"#, ""),
    ] {
        let server = Server::new(move |_, _| reply(status, body));
        let res = check(&server.url());
        let requests = server.requests();
        assert!(
            requests[0]
                .head
                .starts_with("GET /repos/nichijoux/pinpix/releases/latest ")
        );
        if fail.is_empty() {
            assert!(res.unwrap().is_none());
        } else {
            assert!(res.unwrap_err().to_string().contains(fail));
        }
    }
    let server = Server::new(|_, _| reply(200, &" ".repeat(BODY_LIMIT + 1)));
    assert!(check(&server.url()).is_err());
}

fn redirect(location: &str) -> Vec<u8> {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n").into_bytes()
}

#[test]
fn current_tag_skips_api_and_invalid_redirects_fall_back() {
    let api = Server::new(|_, _| reply(429, ""));
    let mode = current_mode();
    let cancel = Cancel::default();
    let check = |location: String| {
        let web = Server::new(move |_, _| redirect(&location));
        fetch(&web.url(), &api.url(), "1.2.0", ARCH, mode, &cancel)
    };
    let path = "/nichijoux/pinpix/releases/tag/v1.2.0";
    assert!(check(path.into()).unwrap().is_none());
    assert!(api.requests().is_empty());
    for bad in [
        format!("{}{path}", api.url()),
        path.replace("nichijoux", "other"),
        format!("{path}/extra"),
    ] {
        assert!(check(bad).unwrap_err().to_string().contains("429"));
    }
    assert_eq!(api.requests().len(), 3);
}

#[test]
fn rate_limited_updates_download_from_the_tag() {
    let mode = current_mode();
    let cancel = Cancel::default();
    let name = mode.package_name("1.3.0", ARCH);
    let sums = format!("{:x}  {name}", Sha256::digest(b"package"));
    let asset = format!("/{REPO}/releases/download/v1.3.0/{name}");
    let web = Server::new(move |_, req| match req.head.split_whitespace().nth(1) {
        Some("/nichijoux/pinpix/releases/latest") => {
            redirect("/nichijoux/pinpix/releases/tag/v1.3.0")
        }
        Some("/nichijoux/pinpix/releases/download/v1.3.0/SHA256SUMS.txt") => reply(200, &sums),
        Some(path) if path == asset => reply(200, "package"),
        _ => reply(404, ""),
    });
    let base = web.url();
    for status in [403, 429] {
        let api = Server::new(move |_, _| reply(status, ""));
        let r = fetch(&base, &api.url(), "1.2.0", ARCH, mode, &cancel)
            .unwrap()
            .unwrap();
        assert_eq!(r.html_url, format!("{base}/{REPO}/releases/tag/v1.3.0"));
        assert_eq!(api.requests().len(), 1);
        let dir = tempfile::tempdir().unwrap();
        let path = r.download(dir.path(), &cancel, |_| {}).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"package");
    }
    let requests = web.requests();
    assert!(requests[0].head.starts_with("HEAD "));
    assert!(requests[1].head.contains("/SHA256SUMS.txt "));
}

fn package(url: String, size: u64, payload: &[u8]) -> (Release, Server) {
    let mode = current_mode();
    let name = mode.package_name("1.3.0", ARCH);
    let manifest = format!("{:x}  {name}", Sha256::digest(payload));
    let sums = Server::new(move |_, _| reply(200, &manifest));
    let release = Release {
        version: "1.3.0".into(),
        mode,
        asset: Asset { name, url, size },
        checksum_url: sums.url(),
        ..Default::default()
    };
    (release, sums)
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
    let (a, _sums) = package(server.url(), 9, b"synthetic");
    let stop = Cancel::default();
    let mut got = Progress::default();
    let path = a.download(&cache, &stop, |p| got = p).unwrap();
    assert_eq!(path, cache.join(&a.asset.name));
    assert_eq!((got.percent, got.received, got.total), (100., 9, 9));
    stop.cancel();
    assert_eq!(
        a.download(&cache, &stop, |_| panic!())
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
    let (a, _sums) = package(server.url(), 0, b"installer payload");
    let path = a.download(&cache, &Cancel::default(), |p| got = p).unwrap();
    assert_eq!(path, cache.join(&a.asset.name));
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
    let (mut a, sums) = package(server.url(), 1000, b"payload");
    let valid = a.asset.name.clone();
    for name in [
        "",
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
        a.asset.name = name.into();
        let e = a
            .download(d.path(), &Cancel::default(), |_| panic!())
            .unwrap_err();
        assert!(e.to_string().contains("安装方式"), "{e}");
    }
    assert!(server.requests().is_empty());
    assert!(sums.requests().is_empty());
    a.asset.name = valid;
    for i in 0..2 {
        let err = a
            .download(d.path(), &Cancel::default(), |p| assert!(p.percent < 100.))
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
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let (a, _sums) = package(
        format!("http://{}", listener.local_addr().unwrap()),
        100,
        b"payload",
    );
    let dest = d.path().join(&a.asset.name);
    fs::write(&dest, "valid").unwrap();
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let worker = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = vec![0; 1024];
        assert!(socket.read(&mut request).unwrap() > 0);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\na")
            .unwrap();
        // No second chunk to trigger a time-based progress callback.
        stop.wait(Duration::from_secs(3)).unwrap_err();
    });
    let err = a
        .download(d.path(), &cancel, |p| {
            assert_eq!(p.received, 1);
            assert_eq!(p.total, 100);
            assert_eq!(p.percent, 1.);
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
        "body": "  notes \n",
        "published_at": "2025-01-02T03:04:05Z",
        "html_url": "https://example.invalid/releases/v1.3.0",
        "assets": [
            {"name": "older-setup-amd64.exe"},
            {"name": "older-amd64-portable.exe"},
            {"name": "pinpix-setup-1.3.0-amd64.exe", "size": 500, "browser_download_url": "https://example.invalid/setup.exe"},
            {"name": "PinPix-1.3.0-windows-amd64-portable.exe", "size": 400, "browser_download_url": "https://example.invalid/portable.exe"},
            {"name": "PinPix.exe", "size": 400, "browser_download_url": "https://example.invalid/PinPix.exe"},
            {"name": "SHA256SUMS.txt", "size": 128, "browser_download_url": "https://example.invalid/SHA256SUMS.txt"}
        ]
    })
    .to_string();
    let web = Server::new(|_, _| redirect("/nichijoux/pinpix/releases/tag/v1.3.0"));
    let cancel = Cancel::default();
    let server = Server::new(move |_, _| reply(200, &body));
    for (mode, name) in [
        (
            InstallMode::Portable,
            "PinPix-1.3.0-windows-amd64-portable.exe",
        ),
        (InstallMode::Installer, "pinpix-setup-1.3.0-amd64.exe"),
    ] {
        let r = fetch(&web.url(), &server.url(), "1.1.1", "amd64", mode, &cancel)
            .unwrap()
            .unwrap();
        assert_eq!(r.version, "1.3.0");
        assert_eq!(r.notes, "notes");
        assert_eq!(r.html_url, "https://example.invalid/releases/v1.3.0");
        assert_eq!(
            r.published.unwrap().to_rfc3339(),
            "2025-01-02T03:04:05+00:00"
        );
        assert_eq!(r.asset.name, name);
        assert_eq!(r.mode, mode);
        assert_eq!(r.checksum_url, "https://example.invalid/SHA256SUMS.txt");
        assert!(mode.accepts(name, &r.version, "amd64"));
        assert!(!mode.accepts(name, &r.version, "arm64"));
        assert!(!mode.accepts("manual.exe", &r.version, "amd64"));
    }
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    let head = requests[0].head.to_ascii_lowercase();
    assert!(head.starts_with("get /repos/nichijoux/pinpix/releases/tags/v1.3.0 http/"));
    assert!(head.contains("accept: application/vnd.github+json"));
    assert!(head.contains("user-agent: pinpix-updater/1.1.1"));
    let portable = InstallMode::Portable;
    assert!(!portable.accepts("PinPix.exe", "1.3.0", "arm64"));
    assert!(!portable.accepts("pinpix-setup-1.3.0-amd64.exe", "1.3.0", "amd64"));
    assert!(!portable.accepts("PinPix-../x-windows-amd64-portable.exe", "../x", "amd64"));
}

#[test]
fn sha256_verification_accepts_valid_and_rejects_tampered_or_missing() {
    let payload = b"pinpix-portable-release-binary";
    let digest = format!("{:x}", Sha256::digest(payload));
    let mode = current_mode();
    let name = mode.package_name("1.3.0", ARCH);
    let good = format!("{:064}  other.exe\n{digest}  {name}\n", 0);
    let bad = format!("{}  {name}\n", "f".repeat(64));
    let missing = format!("{digest}  other.exe\n");
    assert_eq!(
        parse_sha256sums(&good, &name.to_ascii_lowercase()).as_deref(),
        Some(digest.as_str())
    );
    assert_eq!(
        parse_sha256sums(
            &format!("\u{feff}{digest} *PinPix test.exe\r\n"),
            "pinpix test.exe"
        ),
        Some(digest.clone())
    );
    assert!(parse_sha256sums(&format!("{digest}  PinPix.exe old"), "PinPix.exe").is_none());
    assert!(parse_sha256sums(&format!("{good}{bad}"), &name).is_none());

    let server = Server::new(move |_, req| match req.head.split_whitespace().nth(1) {
        Some("/SHA256SUMS.txt") => reply(200, &good),
        Some("/package.exe") => reply(200, std::str::from_utf8(payload).unwrap()),
        Some("/bad") => reply(200, &bad),
        Some("/missing") => reply(200, &missing),
        _ => reply(404, ""),
    });
    let dir = tempfile::tempdir().unwrap();
    let cancel = Cancel::default();
    let mut release = Release {
        version: "1.3.0".into(),
        mode,
        asset: Asset {
            name,
            size: payload.len() as u64,
            url: format!("{}/package.exe", server.url()),
        },
        ..Default::default()
    };
    for blank in ["", " "] {
        release.checksum_url = blank.into();
        let err = release
            .download(dir.path(), &cancel, |_| panic!())
            .unwrap_err();
        assert!(err.to_string().contains("SHA256SUMS.txt"));
    }
    assert!(server.requests().is_empty());
    release.checksum_url = format!("{}/SHA256SUMS.txt", server.url());
    let download = || {
        let mut last = Progress::default();
        let path = release.download(dir.path(), &cancel, |p| last = p).unwrap();
        assert_eq!((last.percent, last.received), (100., release.asset.size));
        path
    };
    let ok_path = download();
    assert_eq!(fs::read(&ok_path).unwrap(), payload);
    assert!(
        server.requests()[0]
            .head
            .starts_with("GET /SHA256SUMS.txt ")
    );
    assert_eq!(download(), ok_path);
    let requests = server.requests();
    assert_eq!(requests.len(), 3);
    assert!(requests[2].head.starts_with("GET /SHA256SUMS.txt "));

    fs::write(&ok_path, vec![0; payload.len()]).unwrap();
    assert_eq!(fs::read(download()).unwrap(), payload);
    assert_eq!(server.requests().len(), 5);
    fs::remove_file(&ok_path).unwrap();

    for (path, message, requests) in [("bad", "SHA-256", 2), ("missing", "SHA256SUMS.txt", 1)] {
        release.checksum_url = format!("{}/{path}", server.url());
        let before = server.requests().len();
        let err = release
            .download(dir.path(), &cancel, |p| assert!(p.percent < 100.))
            .unwrap_err();
        assert!(err.to_string().contains(message), "{err}");
        assert_eq!(server.requests().len(), before + requests);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    fs::write(&ok_path, b"cached").unwrap();
    release.checksum_url = format!("{}/SHA256SUMS.txt", server.url());
    release.asset.size += 1;
    let err = release
        .download(dir.path(), &cancel, |_| panic!())
        .unwrap_err();
    assert!(err.to_string().contains("大小"));
    assert_eq!(fs::read(ok_path).unwrap(), b"cached");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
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

    let cache = d.path().join("updates");
    fs::create_dir(&cache).unwrap();
    let staged = cache.join(format!("PinPix-{VERSION}-windows-{ARCH}-portable.exe"));
    fs::write(&staged, b"new-portable-binary").unwrap();
    let unrelated = [
        portable_dir.join("PinPix.exe.bak"),
        portable_dir.join("PinPix.exe.new"),
    ];
    for path in &unrelated {
        fs::write(path, b"user data").unwrap();
    }
    let count = || fs::read_dir(&portable_dir).unwrap().count();
    let original_count = count();
    let timeout =
        apply::replace_executable(&staged, &p_exe, || anyhow::bail!("timeout"), |_| panic!());
    assert_eq!(timeout.unwrap_err().to_string(), "timeout");
    assert_eq!(fs::read(&p_exe).unwrap(), b"old-portable");
    assert_eq!(count(), original_count);
    let rollback = apply::replace_executable(
        &staged,
        &p_exe,
        || Ok(()),
        |_| {
            assert_eq!(fs::read(&p_exe).unwrap(), b"new-portable-binary");
            Err(std::io::Error::other("blocked"))
        },
    );
    assert!(rollback.unwrap_err().to_string().contains("已自动回滚"));
    assert_eq!(fs::read(&p_exe).unwrap(), b"old-portable");
    assert_eq!(count(), original_count);
    apply::replace_executable(
        &staged,
        &p_exe,
        || Ok(()),
        |backup| {
            assert_eq!(fs::read(backup).unwrap(), b"old-portable");
            assert!(apply::valid_cleanup(&p_exe, &cache, &staged, backup));
            assert!(!apply::valid_cleanup(
                &p_exe,
                &cache,
                &staged,
                &unrelated[0]
            ));
            assert!(!apply::valid_cleanup(
                &p_exe,
                &portable_dir,
                &staged,
                backup
            ));
            assert!(!apply::valid_cleanup(&p_exe, &cache, &i_exe, backup));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(fs::read(&p_exe).unwrap(), b"new-portable-binary");
    for path in &unrelated {
        assert_eq!(fs::read(path).unwrap(), b"user data");
    }
    assert!(apply::replace_executable(&p_exe, &p_exe, || panic!(), |_| panic!()).is_err());
}
