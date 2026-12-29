//! Only application diagnostics enter these files. Never forward provider
//! responses, dynamic panic strings, user text or third-party traces.
use log::{LevelFilter, Log, Metadata, Record};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

struct Rolling {
    path: PathBuf,
    file: Option<File>,
    limit: u64,
    size: u64,
    keep: usize,
    closed: bool,
}
fn backup(path: &Path, index: usize) -> PathBuf {
    if index == 0 {
        return path.to_owned();
    }
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}
impl Rolling {
    fn new(path: PathBuf, limit: u64, keep: usize) -> io::Result<Self> {
        let mut r = Self {
            path,
            file: None,
            limit,
            size: 0,
            keep,
            closed: false,
        };
        r.open()?;
        Ok(r)
    }
    fn open(&mut self) -> io::Result<()> {
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(&self.path)?;
        self.size = file.metadata()?.len();
        self.file = Some(file);
        Ok(())
    }
    fn rotate(&mut self) -> io::Result<()> {
        drop(self.file.take());
        for index in (1..=self.keep).rev() {
            let from = backup(&self.path, index - 1);
            let to = backup(&self.path, index);
            if from.try_exists()? && !from.symlink_metadata()?.is_file() {
                return Err(io::Error::other("log backup is not a regular file"));
            }
            if to.try_exists()? {
                fs::remove_file(&to)?;
            }
            if from.try_exists()? {
                fs::rename(&from, &to)?;
            }
        }
        self.open()
    }
    fn line(&mut self, mut line: String) -> io::Result<()> {
        if self.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if self.file.is_none() {
            self.open()?;
        }
        line.truncate(line.floor_char_boundary(self.limit as usize - 1));
        line.push('\n');
        if self.size + line.len() as u64 > self.limit {
            self.rotate()?;
        }
        let f = self.file.as_mut().unwrap();
        if let Err(e) = f.write_all(line.as_bytes()) {
            self.file = None;
            return Err(e);
        }
        self.size += line.len() as u64;
        Ok(())
    }
    fn close(&mut self) -> io::Result<()> {
        self.closed = true;
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        Ok(())
    }
}
struct DiagnosticLog(Mutex<Rolling>, Mutex<Option<File>>);
static ACTIVE: OnceLock<DiagnosticLog> = OnceLock::new();
impl Log for DiagnosticLog {
    fn enabled(&self, m: &Metadata) -> bool {
        (m.target().starts_with("pinpix") || m.target().starts_with("PinPix"))
            && m.level() <= log::Level::Info
    }
    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let line = format!(
            "{} {} {}:{} {}",
            chrono::Local::now().to_rfc3339(),
            r.level(),
            r.file().unwrap_or("?"),
            r.line().unwrap_or(0),
            r.args()
        );
        if let Ok(mut writer) = self.0.lock() {
            let _ = writer.line(line);
        }
    }
    fn flush(&self) {
        if let Ok(mut writer) = self.0.lock()
            && let Some(f) = &mut writer.file
        {
            let _ = f.sync_all();
        }
    }
}
pub fn init(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let regular = Mutex::new(Rolling::new(dir.join("pinpix.log"), 5 << 20, 3)?);
    let crash = dir.join("crash.log");
    if fs::metadata(&crash).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = fs::rename(&crash, backup(&crash, 1));
    }
    let crash = OpenOptions::new().create(true).append(true).open(crash)?;
    ACTIVE
        .set(DiagnosticLog(regular, Mutex::new(Some(crash))))
        .map_err(|_| io::Error::other("logger already initialized"))?;
    let logger = ACTIVE.get().unwrap();
    log::set_logger(logger).map_err(io::Error::other)?;
    log::set_max_level(LevelFilter::Info);
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(mut output) = logger.1.try_lock()
            && let Some(f) = output.as_mut()
        {
            // Keep static fault messages, but never format an error or another
            // dynamic value into the crash report (it may contain user text).
            let message = info
                .payload()
                .downcast_ref::<&'static str>()
                .copied()
                .filter(|s| s.len() <= 160 && !s.contains(['\n', '\r']))
                .unwrap_or("runtime failure");
            let _ = writeln!(
                f,
                "{} panic: {} at {} on {:?}\n{}",
                chrono::Local::now(),
                message,
                info.location().map(|p| p.to_string()).unwrap_or_default(),
                std::thread::current().id(),
                std::backtrace::Backtrace::force_capture()
            );
            let _ = f.sync_all();
        }
    }));
    Ok(())
}
/// Flush and close both files while the instance lock is still owned.
pub fn finish() {
    if let Some(logger) = ACTIVE.get() {
        if let Ok(mut regular) = logger.0.lock() {
            let _ = regular.close();
        }
        if let Ok(mut crash) = logger.1.lock()
            && let Some(f) = crash.take()
        {
            let _ = f.sync_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotating_log_recovers_and_caps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pinpix.log");
        let mut w = Rolling::new(path.clone(), 50, 3).unwrap();
        w.line("中文".repeat(40)).unwrap();
        fs::create_dir(backup(&path, 1)).unwrap();
        assert!(w.line("abc".into()).is_err());
        fs::remove_dir(backup(&path, 1)).unwrap();
        for i in 0..40 {
            w.line(format!("line {i:04}")).unwrap();
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 4);
        for i in 0..4 {
            assert!(fs::metadata(backup(&path, i)).unwrap().len() <= 50);
        }
        assert!(fs::read_to_string(path).unwrap().ends_with("line 0039\n"));
    }
    #[test]
    fn concurrent_bounded_records() {
        let d = tempfile::tempdir().unwrap();
        let w = Mutex::new(Rolling::new(d.path().join("out"), 4096, 3).unwrap());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..100 {
                        w.lock().unwrap().line("entry".into()).unwrap();
                    }
                });
            }
        });
        let lines: usize = fs::read_dir(d.path())
            .unwrap()
            .map(|f| {
                fs::read_to_string(f.unwrap().path())
                    .unwrap()
                    .matches("entry\n")
                    .count()
            })
            .sum();
        assert_eq!(lines, 800)
    }
}

/// UI errors may contain arbitrary server content. Keep only a fixed category
/// or a three digit HTTP status in the file logger.
pub fn remote_error(e: &anyhow::Error) -> String {
    if e.chain().any(|s| {
        s.downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_timeout)
            || s.downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::TimedOut)
    }) {
        return "request timed out".into();
    }
    if e.chain()
        .any(|s| matches!(s.to_string().as_str(), "cancelled" | "canceled"))
    {
        return "request canceled".into();
    }
    for error in e.chain() {
        let message = error.to_string();
        for status in message.split("HTTP ").skip(1) {
            if let Some(code) = status.get(..3)
                && matches!(code.as_bytes()[0], b'1'..=b'5')
                && code.bytes().all(|b| b.is_ascii_digit())
            {
                return format!("HTTP {code}");
            }
        }
    }
    "remote request failed".into()
}

#[cfg(test)]
#[test]
fn close_is_idempotent_and_reopen_keeps_limit() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("pinpix.log");
    let mut log = Rolling::new(file.clone(), 64, 3).unwrap();
    log.line("first".into()).unwrap();
    log.close().unwrap();
    log.close().unwrap();
    assert_eq!(
        log.line("after close".into()).unwrap_err().kind(),
        io::ErrorKind::BrokenPipe
    );
    assert_eq!(fs::read(&file).unwrap(), b"first\n");
    let mut writer = Rolling::new(file.clone(), 64, 3).unwrap();
    writer.line("a".repeat(200)).unwrap();
    writer.close().unwrap();
    assert_eq!(fs::metadata(&file).unwrap().len(), 64);
    assert_eq!(fs::read(backup(&file, 1)).unwrap(), b"first\n");
}
