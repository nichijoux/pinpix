//! Compatible with MyGo v0.10.0's Windows socket and first-byte lock.
//! The listener is ready before storage initialization. Its queue survives
//! until GPUI can accept focus requests. It never opens user-provided files.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::Shutdown,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use uds_windows::{UnixListener, UnixStream};
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx},
    UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
};

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    pub args: Vec<String>,
    pub working_dir: String,
}
impl Launch {
    pub fn current() -> Self {
        Self {
            args: env::args_os()
                .skip(1)
                .map(|s| s.to_string_lossy().into_owned())
                .collect(),
            working_dir: env::current_dir().unwrap_or_default().display().to_string(),
        }
    }
}

pub fn socket_path(identity: &str, dirs: &[PathBuf]) -> PathBuf {
    let digest = format!("{:x}", Sha256::digest(identity.as_bytes()));
    let name = format!("mygo--1-{}.sock", &digest[..12]);
    dirs.iter()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| {
            if p == Path::new(".") {
                PathBuf::from(&name)
            } else {
                p.join(&name)
            }
        })
        .find(|p| p.to_string_lossy().len() < 100)
        .unwrap_or_else(|| Path::new("/tmp").join(&name))
}
pub fn production_path() -> PathBuf {
    socket_path(
        &format!("{}\nPinPix", crate::ID),
        &[
            env::var_os("XDG_RUNTIME_DIR").unwrap_or_default().into(),
            env::temp_dir(),
        ],
    )
}

pub struct Instance {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
    _lock: File,
    pub launches: async_channel::Receiver<Launch>,
}
const TIMEOUT: Option<Duration> = Some(Duration::from_secs(2));
fn forward(path: &Path, message: &Launch) -> bool {
    let Ok(mut conn) = UnixStream::connect(path) else {
        return false;
    };
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let _ = conn.set_write_timeout(TIMEOUT);
    let _ = conn.set_read_timeout(TIMEOUT);
    if let Ok(data) = serde_json::to_vec(message)
        && conn.write_all(&data).is_ok()
    {
        let _ = conn.shutdown(Shutdown::Write);
        let _ = conn.read(&mut [0]);
    }
    true
}
impl Instance {
    pub fn acquire(path: PathBuf, msg: Launch) -> io::Result<Option<Self>> {
        let mut delay = Duration::from_millis(5);
        loop {
            if forward(&path, &msg) {
                return Ok(None);
            }
            let file = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(path.with_extension("lock"))?;
            let result = unsafe {
                LockFileEx(
                    HANDLE(file.as_raw_handle()),
                    LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                    None,
                    1,
                    0,
                    &mut Default::default(),
                )
            };
            match result {
                Ok(()) => return Self::listen(file, path).map(Some),
                Err(e) if e.code() == windows_core::HRESULT::from_win32(33) => {
                    thread::sleep(delay);
                    delay = (delay * 2).min(Duration::from_millis(100));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    fn listen(file: File, path: PathBuf) -> io::Result<Self> {
        if let Err(e) = fs::remove_file(&path)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
        let listener = UnixListener::bind(&path)?;
        let (tx, launches) = async_channel::bounded(64);
        let stop = Arc::new(AtomicBool::new(false));
        let quit = stop.clone();
        let worker = thread::Builder::new()
            .name("instance".into())
            .spawn(move || {
                loop {
                    let Ok((mut stream, _)) = listener.accept() else {
                        break;
                    };
                    if quit.load(Ordering::Acquire) {
                        break;
                    }
                    if stream.set_read_timeout(TIMEOUT).is_err() {
                        continue;
                    }
                    // A complete JSON document is enough. AF_UNIX on Windows
                    // can report reset instead of EOF on a half-closed stream.
                    let reader = io::BufReader::new((&mut stream).take(1 << 20));
                    if let Some(Ok(msg)) = serde_json::Deserializer::from_reader(reader)
                        .into_iter::<Launch>()
                        .next()
                    {
                        if !quit.load(Ordering::Acquire) {
                            let _ = tx.try_send(msg);
                        }
                    }
                    let _ = stream.shutdown(Shutdown::Both);
                    if quit.load(Ordering::Acquire) {
                        break;
                    }
                }
            })?;
        Ok(Self {
            path,
            _lock: file,
            stop,
            listener: Some(worker),
            launches,
        })
    }
    /// Signal from the GPUI quit callback. The owner joins the listener
    /// later and keeps the OS lock alive through background cleanup.
    pub fn stop_signal(&self) -> impl Fn() + Send + 'static + use<> {
        let stop = self.stop.clone();
        let path = self.path.clone();
        move || {
            if !stop.swap(true, Ordering::AcqRel) {
                let _ = UnixStream::connect(&path);
            }
        }
    }
    pub fn stop_accepting(&mut self) {
        if let Some(worker) = self.listener.take() {
            // Wake accept without a permanent polling timer in a tray-only app.
            self.stop_signal()();
            let _ = worker.join();
            let _ = fs::remove_file(&self.path);
        }
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        self.stop_accepting();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_name_and_queued_handoff() {
        assert_eq!(
            socket_path("PinPix", &[".".into()]),
            Path::new("mygo--1-7d3965d4d5d3.sock")
        );
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("i.sock");
        let msg = || Launch {
            args: vec!["含 空格.png".into()],
            working_dir: "D:\\测试".into(),
        };
        let first = Instance::acquire(path.clone(), msg()).unwrap().unwrap();
        assert!(Instance::acquire(path.clone(), msg()).unwrap().is_none());
        assert_eq!(first.launches.recv_blocking().unwrap(), msg());
        drop(first);
        assert!(!path.exists());
        assert!(Instance::acquire(path, msg()).unwrap().is_some());
    }
}
