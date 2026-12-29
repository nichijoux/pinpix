//! The comparison script can add a standalone peer linked only to the
//! previous framework's instance API. The ordinary suite needs only Rust.
use pinpix::instance::{Instance, Launch, socket_path};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Barrier},
    thread,
    time::{Duration, Instant},
};

const NAME: &str = "mygo--1-b43f66678846.sock";
fn launch(i: usize) -> Launch {
    Launch {
        args: vec![format!("{i}")],
        working_dir: "D:\\模拟".into(),
    }
}
#[test]
fn packaged_socket_key_priority_and_utf8_limit() {
    let id = format!("{}\nPinPix", pinpix::ID);
    assert_eq!(socket_path(&id, &[".".into()]), Path::new(NAME));
    assert_eq!(
        socket_path(&id, &[PathBuf::new(), "short".into()]),
        Path::new("short").join(NAME)
    );
    let long = "图".repeat(25);
    assert_eq!(
        socket_path(&id, &[long.into(), "next".into()]),
        Path::new("next").join(NAME)
    );
    let at_limit = "a".repeat(99 - NAME.len());
    assert_eq!(
        socket_path(&id, &[(&at_limit).into(), "tmp".into()]),
        Path::new("tmp").join(NAME)
    );
    assert_eq!(socket_path(&id, &[]), Path::new("/tmp").join(NAME));
}

#[test]
fn cold_start_has_one_owner_and_restart_waits_for_unlock() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("start.sock");
    const N: usize = 12;
    let bar = Arc::new(Barrier::new(N));
    let attempts: Vec<_> = (0..N)
        .map(|i| {
            let (path, bar) = (path.clone(), bar.clone());
            thread::spawn(move || {
                bar.wait();
                (i, Instance::acquire(path, launch(i)).unwrap())
            })
        })
        .collect();
    let mut owners = Vec::new();
    for join in attempts {
        let (i, instance) = join.join().unwrap();
        if let Some(owner) = instance {
            owners.push((i, owner));
        }
    }
    assert_eq!(owners.len(), 1);
    let (id, mut first) = owners.pop().unwrap();
    let mut delivered = std::iter::from_fn(|| first.launches.try_recv().ok())
        .map(|m| m.args[0].parse::<usize>().unwrap())
        .collect::<Vec<_>>();
    delivered.push(id);
    delivered.sort_unstable();
    assert_eq!(delivered, (0..N).collect::<Vec<_>>());
    first.stop_accepting();
    assert!(!path.exists());
    let next = thread::spawn(move || Instance::acquire(path, launch(N)).unwrap());
    thread::sleep(Duration::from_millis(125));
    assert!(
        !next.is_finished(),
        "stopped listener lost its first-byte lock"
    );
    drop(first);
    let replacement = next.join().unwrap().unwrap();
    drop(replacement);
}

fn isolated(exe: &Path, cwd: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(cwd)
        .env("XDG_RUNTIME_DIR", ".")
        .env("MYGO_GENERATE", "")
        .env("XDG_ACTIVATION_TOKEN", "")
        .env("DESKTOP_STARTUP_ID", "");
    for key in [
        "TEMP",
        "TMP",
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
    ] {
        let dir = cwd.join(key);
        fs::create_dir_all(&dir).unwrap();
        cmd.env(key, dir);
    }
    let file = cwd.join("block-storage");
    fs::write(&file, b"original").unwrap();
    cmd.env("PINPIX_DATA_DIR", file);
    cmd
}
fn run(mut cmd: Command) {
    let mut child = cmd.spawn().unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "peer {status}");
            return;
        }
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("peer timed out")
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn unicode_launch_before_storage_and_compatible_peer() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let socket = dir.path().join(NAME);
    assert!(socket.to_string_lossy().len() < 108);
    let owner = Instance::acquire(socket.clone(), launch(1))
        .unwrap()
        .unwrap();
    let rust = Path::new(env!("CARGO_BIN_EXE_PinPix"));
    let legacy = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/mygo-peer/peer.exe");
    let compare = env::var("PINPIX_COMPARE_MYGO").as_deref() == Ok("1");
    for exe in std::iter::once(rust).chain(compare.then_some(legacy.as_path())) {
        let mut cmd = isolated(exe, dir.path());
        cmd.args(["notify", "双向 验证.txt"]);
        run(cmd);
        let msg = owner.launches.try_recv().unwrap();
        assert_eq!(msg.args, ["notify", "双向 验证.txt"]);
        assert_eq!(Path::new(&msg.working_dir).canonicalize().unwrap(), cwd);
    }
    drop(owner);
    if compare {
        let mut command = isolated(&legacy, dir.path());
        let mut process = command
            .arg("hold")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line.trim(), "ready");
        assert!(socket.exists());
        run(isolated(rust, dir.path()));
        writeln!(process.stdin.take().unwrap(), "done").unwrap();
        assert!(process.wait().unwrap().success());
        println!("paired with MyGo v0.10.0 in both directions");
    }
    assert_eq!(
        fs::read(dir.path().join("block-storage")).unwrap(),
        b"original"
    );
    assert!(!dir.path().join("APPDATA/PinPix").exists());
    let owner = Instance::acquire(socket, launch(3)).unwrap().unwrap();
    drop(owner);
}
