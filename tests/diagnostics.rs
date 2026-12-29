use pinpix::diagnostics;
use std::{env, fs, path::Path, process::Command};

fn isolated(exe: &Path, dir: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(dir).env("XDG_RUNTIME_DIR", ".");
    for key in [
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "PINPIX_DATA_DIR",
        "HOME",
        "USERPROFILE",
    ] {
        let path = dir.join(key);
        fs::create_dir_all(&path).unwrap();
        cmd.env(key, path);
    }
    cmd
}

#[test]
fn crash_rotation_and_private_diagnostics_in_child() {
    const FLAG: &str = "PINPIX_RUST_CRASH_CHILD";
    if env::var(FLAG).as_deref() == Ok("run") {
        let cwd = env::current_dir().unwrap();
        assert_eq!(
            Some(cwd.join("PINPIX_DATA_DIR").as_os_str()),
            env::var_os("PINPIX_DATA_DIR").as_deref()
        );
        diagnostics::init(&cwd.join("logs")).unwrap();
        log::info!(target:"pinpix::fixture","standard logger marker");
        log::warn!(target:"PinPix::fixture","structured logger marker");
        log::error!(target:"external::client","private-fixture-marker");
        let bad = anyhow::anyhow!("HTTP 401: private-fixture-marker");
        log::warn!(target:"PinPix::fixture","remote {}",diagnostics::remote_error(&bad));
        log::logger().flush();
        let _ =
            std::thread::spawn(|| std::panic::panic_any(String::from("private-fixture-marker")))
                .join();
        let _ = std::thread::spawn(|| panic!("crash capture marker")).join();
        panic!("main panic marker");
    }
    for n in [1 << 20, (1 << 20) + 1] {
        let temp = tempfile::tempdir().unwrap();
        let logs = temp.path().join("logs");
        fs::create_dir(&logs).unwrap();
        let old = vec![b'a'; n];
        fs::write(logs.join("crash.log"), &old).unwrap();
        fs::write(logs.join("crash.log.1"), "older").unwrap();
        let mut child = isolated(&env::current_exe().unwrap(), temp.path());
        let result = child
            .env(FLAG, "run")
            .args(["--exact", "crash_rotation_and_private_diagnostics_in_child"])
            .output()
            .unwrap();
        assert!(!result.status.success());
        let crash = fs::read_to_string(logs.join("crash.log")).unwrap();
        let previous = fs::read(logs.join("crash.log.1")).unwrap();
        if n == 1 << 20 {
            assert!(crash.as_bytes().starts_with(&old));
            assert_eq!(previous, b"older");
        } else {
            assert_eq!(previous, old);
            assert!(!crash.as_bytes().starts_with(&old));
        }
        for marker in [
            "panic: crash capture marker",
            "panic: main panic marker",
            "panic: runtime failure",
            "diagnostics.rs",
            "ThreadId(",
        ] {
            assert!(crash.contains(marker), "missing {marker}");
        }
        assert!(crash.lines().count() >= 12, "missing stack frames");
        let normal = fs::read_to_string(logs.join("pinpix.log")).unwrap();
        for marker in [
            "standard logger marker",
            "structured logger marker",
            "remote HTTP 401",
            "diagnostics.rs",
        ] {
            assert!(normal.contains(marker));
        }
        assert!(!normal.contains("panic:"));
        assert!(!crash.contains("private-fixture-marker"));
        assert!(!normal.contains("private-fixture-marker"));
    }
}
#[test]
fn migration_conflict_aborts_before_ui_and_preserves_original() {
    let temp = tempfile::tempdir().unwrap();
    let mut app = isolated(Path::new(env!("CARGO_BIN_EXE_PinPix")), temp.path());
    let data = temp.path().join("PINPIX_DATA_DIR");
    let legacy = temp.path().join("APPDATA/PinPix");
    fs::create_dir(&legacy).unwrap();
    fs::create_dir(data.join("settings.json")).unwrap();
    let original = br#"{"language":"en","watermark_text":"private-fixture-marker"}"#;
    fs::write(legacy.join("settings.json"), original).unwrap();
    let result = app.output().unwrap();
    assert!(!result.status.success());
    let log = fs::read_to_string(data.join("logs/pinpix.log")).unwrap();
    assert!(log.contains("application stopped with error"));
    assert!(log.contains("destination is not a regular file"));
    assert!(!log.contains("private-fixture-marker"));
    assert!(!data.join("window-state.json").exists());
    assert_eq!(fs::read(legacy.join("settings.json")).unwrap(), original);
    assert!(data.join("settings.json").is_dir());
    assert!(
        !temp.path().read_dir().unwrap().any(|p| p
            .unwrap()
            .path()
            .extension()
            .is_some_and(|s| s == "sock"))
    );
}
#[test]
fn remote_summary_is_only_a_category_or_status() {
    assert_eq!(
        diagnostics::remote_error(&anyhow::anyhow!("HTTP 401: secret-key screenshot-body")),
        "HTTP 401"
    );
    assert_eq!(
        diagnostics::remote_error(&anyhow::anyhow!(
            "Post https://host/?key=secret-key: screenshot-body"
        )),
        "remote request failed"
    );
    assert_eq!(
        diagnostics::remote_error(&anyhow::anyhow!("HTTP 901 then HTTP 502 bad")),
        "HTTP 502"
    );
    assert_eq!(
        diagnostics::remote_error(&anyhow::anyhow!("cancelled").context("request")),
        "request canceled"
    );
    let timeout = std::io::Error::from(std::io::ErrorKind::TimedOut);
    assert_eq!(
        diagnostics::remote_error(&anyhow::Error::from(timeout).context("request")),
        "request timed out"
    );
}
