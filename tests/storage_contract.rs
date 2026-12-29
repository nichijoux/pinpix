use pinpix::{
    settings::Settings,
    storage::{Paths, cleanup_updates, save, write_atomic},
};
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

#[test]
fn isolated_startup_uses_the_override_and_migrates_only_owned_files() {
    const FLAG: &str = "PINPIX_STORAGE_CONTRACT";
    if env::var(FLAG).as_deref() != Ok("fixture") {
        let fixture = tempfile::tempdir().unwrap();
        let mut cmd = std::process::Command::new(env::current_exe().unwrap());
        cmd.args([
            "--exact",
            std::thread::current().name().unwrap(),
            "--nocapture",
        ])
        .current_dir(fixture.path())
        .env(FLAG, "fixture")
        .env("XDG_RUNTIME_DIR", ".")
        .env("PINPIX_DATA_DIR", "测试 data");
        for k in [
            "APPDATA",
            "LOCALAPPDATA",
            "USERPROFILE",
            "HOME",
            "TEMP",
            "TMP",
        ] {
            let path = fixture.path().join(k);
            fs::create_dir(&path).unwrap();
            cmd.env(k, path);
        }
        assert!(cmd.status().unwrap().success());
        assert!(fixture.path().join("passed").is_file());
        return;
    }
    let cwd = env::current_dir().unwrap();
    let temp = env::temp_dir();
    let paths = Paths::discover().unwrap();
    let root = cwd.join("测试 data");
    assert_eq!(paths.root, root);
    let old = paths.legacy.as_ref().unwrap();
    assert_eq!(old, &cwd.join("APPDATA/PinPix"));
    assert!(temp.starts_with(&cwd));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    for (key, actual) in [
        ("settings.json", paths.settings()),
        ("captures", paths.captures()),
        ("ocr", paths.ocr()),
        ("logs", paths.logs()),
        ("updates", paths.updates()),
        ("cache", paths.cache()),
        ("temp", paths.temp()),
    ] {
        assert_eq!(root.join(key), actual);
    }
    for (p, data) in [
        ("settings.json", "{\"language\":\"en\"}"),
        ("ocr/detection.onnx", "detector"),
        ("ocr/onnxruntime.dll", "fixture"),
        ("ocr/nested/model.onnx", "model"),
        ("captures/export.png", "user export"),
        ("unrelated.txt", "preserve"),
    ] {
        save(&old.join(p), data.as_bytes()).unwrap();
    }
    for dir in [temp.join("PinPix-Updates"), paths.updates()] {
        let p = dir.join("prior.EXE");
        save(&p, b"expired").unwrap();
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_700_000_000))
            .unwrap();
        save(&dir.join("keep.txt"), b"keep").unwrap();
    }
    paths.initialize().unwrap();
    paths.initialize().unwrap();
    assert_eq!(env::current_dir().unwrap(), cwd);
    assert_eq!(env::temp_dir(), temp);
    for dir in [paths.logs(), paths.temp(), paths.cache()] {
        assert!(dir.is_dir())
    }
    for (key, expected) in [
        ("settings.json", "{\"language\":\"en\"}"),
        ("ocr/detection.onnx", "detector"),
        ("ocr/onnxruntime.dll", "fixture"),
        ("ocr/nested/model.onnx", "model"),
    ] {
        assert_eq!(fs::read_to_string(root.join(key)).unwrap(), expected);
        assert!(!old.join(key).exists());
    }
    assert!(!paths.captures().exists());
    assert_eq!(
        fs::read(old.join("captures/export.png")).unwrap(),
        b"user export"
    );
    assert_eq!(fs::read(old.join("unrelated.txt")).unwrap(), b"preserve");
    for dir in [temp.join("PinPix-Updates"), paths.updates()] {
        assert!(!dir.join("prior.EXE").exists());
        assert_eq!(fs::read(dir.join("keep.txt")).unwrap(), b"keep");
    }
    fs::write("passed", "ok").unwrap();
}

#[test]
fn installation_fallback_invalid_override_and_conflicts() {
    let d = tempfile::tempdir().unwrap();
    let install = d.path().join("install");
    let legacy = d.path().join("old");
    let p = Paths::resolve(&install, Some(legacy.clone()), Some(Path::new("  "))).unwrap();
    assert_eq!(p.root, install.join("data"));
    assert!(!p.fallback && p.fallback_reason.is_none());
    assert_eq!(fs::read_dir(&p.root).unwrap().count(), 0);
    let defaults = Settings::load(&p.settings(), p.captures(), None);
    assert_eq!(defaults.save_dir, p.captures());
    assert!(!p.settings().exists());
    fs::remove_dir(&p.root).unwrap();
    save(&p.root, b"blocked").unwrap();
    assert!(Paths::resolve(&install, None, None).is_err());
    let fallback = Paths::resolve(&install, Some(legacy.clone()), None).unwrap();
    assert!(fallback.fallback && fallback.fallback_reason.is_some());
    assert_eq!(fallback.root, legacy);
    assert!(Paths::resolve(&install, Some(legacy.clone()), Some(&p.root)).is_err());
    let to = d.path().join("explicit");
    let p = Paths::resolve(&install, Some(legacy.clone()), Some(&to)).unwrap();
    assert!(!p.fallback);
    for key in ["settings.json", "ocr/existing.onnx"] {
        save(&legacy.join(key), b"old").unwrap();
        save(&to.join(key), b"new").unwrap();
    }
    p.migrate().unwrap();
    for key in ["settings.json", "ocr/existing.onnx"] {
        assert_eq!(fs::read(legacy.join(key)).unwrap(), b"old");
        assert_eq!(fs::read(to.join(key)).unwrap(), b"new");
    }
    let recurse = Paths::resolve(
        &install,
        Some(legacy.clone()),
        Some(&legacy.join("ocr/data")),
    )
    .unwrap();
    assert!(recurse.migrate().is_err());
    assert_eq!(fs::read(legacy.join("settings.json")).unwrap(), b"old");
    fs::remove_file(to.join("settings.json")).unwrap();
    fs::create_dir(to.join("settings.json")).unwrap();
    assert!(p.migrate().is_err());
    assert_eq!(fs::read(legacy.join("settings.json")).unwrap(), b"old");
    assert!(to.join("settings.json").is_dir());
    assert_eq!(fs::read(install.join("data")).unwrap(), b"blocked");
}

#[test]
fn migrate_between_temporary_and_build_volumes() {
    let legacy = tempfile::tempdir().unwrap();
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&target).unwrap();
    let install = tempfile::tempdir_in(target).unwrap();
    let p = Paths::resolve(install.path(), Some(legacy.path().to_path_buf()), None).unwrap();
    let source = legacy.path().join("ocr/model.onnx");
    save(&source, &vec![0x53; 1_048_577]).unwrap();
    save(&legacy.path().join("keep"), b"keep").unwrap();
    let separate = source.components().next() != p.root.components().next();
    println!("cross-volume={separate}");
    p.migrate().unwrap();
    assert!(!source.exists());
    assert_eq!(
        fs::read(p.ocr().join("model.onnx")).unwrap(),
        vec![0x53; 1_048_577]
    );
    assert_eq!(fs::read_dir(p.ocr()).unwrap().count(), 1);
    assert_eq!(fs::read(legacy.path().join("keep")).unwrap(), b"keep");
}

#[test]
fn atomic_replacement_and_exact_age_non_recursive_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    for content in ["first", "updated"] {
        save(&path, content.as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
    }
    let error = write_atomic(&path, |w| {
        w.write_all(b"partial")?;
        Err(io::ErrorKind::WriteZero.into())
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
    assert_eq!(fs::read(&path).unwrap(), b"updated");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let now = UNIX_EPOCH + Duration::from_secs(1_736_467_200);
    let cutoff = now - Duration::from_secs(7 * 86400);
    for (name, stamp, remove) in [
        ("exact.EXE", cutoff, true),
        ("exact.PaRt", cutoff, true),
        ("new.exe", cutoff + Duration::from_secs(1), false),
        ("future.part", now + Duration::from_secs(3600), false),
        ("not.exe.txt", cutoff, false),
        ("folder.exe/keep.exe", cutoff, false),
    ] {
        let target = dir.path().join(name);
        save(&target, b"fixture").unwrap();
        fs::File::options()
            .write(true)
            .open(&target)
            .unwrap()
            .set_modified(stamp)
            .unwrap();
        cleanup_updates(dir.path(), now);
        assert_eq!(target.exists(), !remove, "{name}");
    }
}
