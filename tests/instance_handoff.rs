//! Exercise the compiled GUI executable before it can initialize storage.
//! This integration test is a separate process with one test and a private
//! current directory so even Windows' short AF_UNIX path limit is respected.
use pinpix::instance::{Instance, Launch, socket_path};
use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

struct Restore(PathBuf);
impl Drop for Restore {
    fn drop(&mut self) {
        env::set_current_dir(&self.0).unwrap();
    }
}

#[test]
fn packaged_entry_forwards_before_touching_storage() {
    let dir = tempfile::tempdir().unwrap();
    let _restore = Restore(env::current_dir().unwrap());
    env::set_current_dir(dir.path()).unwrap();
    let cwd = env::current_dir().unwrap();
    let invalid = cwd.join("not-a-directory");
    fs::write(&invalid, b"unchanged").unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_PinPix"));
    cmd.current_dir(&cwd)
        .env("XDG_RUNTIME_DIR", ".")
        .env("PINPIX_DATA_DIR", &invalid);
    for key in [
        "APPDATA",
        "LOCALAPPDATA",
        "HOME",
        "USERPROFILE",
        "TEMP",
        "TMP",
    ] {
        let folder = cwd.join(key);
        fs::create_dir(&folder).unwrap();
        cmd.env(key, folder);
    }
    let launch = || Launch {
        args: vec!["--test-handoff".into(), "中文 空格.png".into()],
        working_dir: cwd.display().to_string(),
    };
    cmd.args(launch().args);
    let socket = socket_path(&format!("{}\nPinPix", pinpix::ID), &[".".into()]);
    let run = |cmd: &mut Command| {
        let t = Instant::now();
        let mut child = cmd.spawn().unwrap();
        loop {
            if let Some(exit) = child.try_wait().unwrap() {
                break exit;
            }
            if t.elapsed() > Duration::from_secs(15) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("isolated launcher stalled");
            }
            thread::sleep(Duration::from_millis(10));
        }
    };
    assert!(
        !run(&mut cmd).success(),
        "invalid root should abort startup"
    );
    assert!(!socket.exists());
    let mut owner = Instance::acquire(socket.clone(), launch())
        .unwrap()
        .unwrap();
    for _ in 0..2 {
        assert!(run(&mut cmd).success());
        assert_eq!(owner.launches.try_recv().unwrap(), launch());
    }
    let signal = owner.stop_signal();
    signal();
    signal();
    owner.stop_accepting();
    assert!(owner.launches.is_closed() && !socket.exists());
    assert_eq!(fs::read(&invalid).unwrap(), b"unchanged");
    for path in ["APPDATA", "LOCALAPPDATA", "HOME", "USERPROFILE"] {
        assert_eq!(fs::read_dir(path).unwrap().count(), 0);
    }
    drop(owner);
    let first = Instance::acquire(socket, launch()).unwrap().unwrap();
    drop(first);
}
