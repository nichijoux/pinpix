//! Paths belong to one instance. None of these operations change the process
//! environment, the current directory, or the system temp location.
use std::os::windows::fs::MetadataExt;
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tempfile::NamedTempFile;

#[derive(Clone)]
pub struct Paths {
    pub root: PathBuf,
    pub legacy: Option<PathBuf>,
    pub fallback: bool,
    pub fallback_reason: Option<io::ErrorKind>,
}

impl Paths {
    pub fn discover() -> io::Result<Self> {
        Self::for_executable(&env::current_exe()?)
    }

    pub(crate) fn for_executable(exe: &Path) -> io::Result<Self> {
        let legacy = env::var_os("APPDATA")
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(p).join("PinPix"));
        let override_path = env::var_os("PINPIX_DATA_DIR").map(PathBuf::from);
        let install = exe.parent().ok_or(io::ErrorKind::InvalidInput)?;
        Self::resolve(install, legacy, override_path.as_deref())
    }

    pub fn resolve(
        install: &Path,
        legacy: Option<PathBuf>,
        override_path: Option<&Path>,
    ) -> io::Result<Self> {
        let mut fallback_reason = None;
        let mut root = install.join("data");
        if let Some(path) = override_path.filter(|p| !p.to_string_lossy().trim().is_empty()) {
            root = std::path::absolute(path)?;
            writable(&root)?;
        } else if let Err(e) = writable(&root) {
            fallback_reason = Some(e.kind());
            root = legacy.clone().ok_or(e)?;
            writable(&root)?;
        }
        Ok(Self {
            root,
            legacy,
            fallback: fallback_reason.is_some(),
            fallback_reason,
        })
    }

    pub fn settings(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }
    pub fn temp(&self) -> PathBuf {
        self.root.join("temp")
    }
    pub fn captures(&self) -> PathBuf {
        self.root.join("captures")
    }
    pub fn ocr(&self) -> PathBuf {
        self.root.join("ocr")
    }
    pub fn updates(&self) -> PathBuf {
        self.root.join("updates")
    }

    pub fn initialize(&self) -> io::Result<()> {
        self.migrate()?;
        for dir in [self.updates(), env::temp_dir().join("PinPix-Updates")] {
            cleanup_updates(&dir, SystemTime::now());
        }
        for dir in [self.cache(), self.temp(), self.logs()] {
            fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn migrate(&self) -> io::Result<()> {
        let Some(old) = &self.legacy else {
            return Ok(());
        };
        if !old.try_exists()? {
            return Ok(());
        }
        let root = self.root.canonicalize()?;
        let legacy = old.canonicalize()?;
        if legacy == root {
            return Ok(());
        }
        let ocr = old.join("ocr");
        if ocr.try_exists()? && root.starts_with(ocr.canonicalize()?) {
            return Err(io::Error::other(
                "data directory cannot be inside the legacy OCR directory",
            ));
        }
        migrate_file(&old.join("settings.json"), &self.settings())?;
        if ocr.try_exists()? {
            migrate_dir(&ocr, &self.ocr())?;
        }
        let _ = fs::remove_dir(old);
        Ok(())
    }
}
fn writable(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    NamedTempFile::new_in(path)?.close()
}

pub(crate) fn regular(meta: &fs::Metadata) -> bool {
    meta.is_file() && meta.file_attributes() & 0x400 == 0 // FILE_ATTRIBUTE_REPARSE_POINT
}
fn migrate_dir(src: &Path, dst: &Path) -> io::Result<()> {
    for dir in [src, dst] {
        match fs::symlink_metadata(dir) {
            Ok(m) if !m.is_dir() || m.file_attributes() & 0x400 != 0 => {
                return Err(io::Error::other(
                    "refusing to follow non-directory or junction",
                ));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    for item in fs::read_dir(src)? {
        let item = item?;
        let to = dst.join(item.file_name());
        if item.file_type()?.is_dir() {
            migrate_dir(&item.path(), &to)?
        } else {
            migrate_file(&item.path(), &to)?
        }
    }
    let _ = fs::remove_dir(src);
    Ok(())
}

fn migrate_file(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(src) {
        Ok(m) if regular(&m) => m,
        Ok(_) => return Err(io::Error::other("refusing to migrate non-regular file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    match fs::symlink_metadata(dst) {
        Ok(m) if regular(&m) => return Ok(()),
        Ok(_) => {
            return Err(io::Error::other(
                "migration destination is not a regular file",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    fs::create_dir_all(parent_dir(dst))?;
    // Do not allow Win32 to copy directly to the final path across volumes.
    // The fallback stages and verifies every byte, then commits without
    // replacing a file created after the existence check.
    use windows::{
        Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW},
        core::HSTRING,
    };
    if unsafe { MoveFileExW(&HSTRING::from(src), &HSTRING::from(dst), MOVE_FILE_FLAGS(0)) }.is_err()
    {
        copy_verified(src, dst, meta.len())?;
    }
    log::info!("migrated application file");
    Ok(())
}

fn copy_verified(src: &Path, dst: &Path, len: u64) -> io::Result<()> {
    let mut file = File::open(src)?;
    let mut temp = NamedTempFile::new_in(parent_dir(dst))?;
    if io::copy(&mut file, &mut temp)? != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dst)?;
    drop(file);
    if fs::remove_file(src).is_err() {
        log::warn!("legacy copy retained after migration")
    }
    Ok(())
}

/// Read a complete region from an immutable shared temporary file.
pub(crate) fn read_at(file: &File, mut pos: u64, mut dest: &mut [u8]) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !dest.is_empty() {
        let n = file.seek_read(dest, pos)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        pos += n as u64;
        dest = &mut dest[n..]
    }
    Ok(())
}

pub(crate) fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
pub fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let dir = parent_dir(path);
    fs::create_dir_all(dir)?;
    let mut tmp = NamedTempFile::new_in(dir)?;
    write(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
pub fn save(path: &Path, data: &[u8]) -> io::Result<()> {
    write_atomic(path, |f| f.write_all(data))
}
pub fn cleanup_updates(dir: &Path, now: SystemTime) {
    let items = match fs::read_dir(dir) {
        Ok(items) => items,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                log::warn!("cannot inspect update cache: {:?}", e.kind())
            }
            return;
        }
    };
    for entry in items.flatten() {
        let p = entry.path();
        if !p
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("part"))
        {
            continue;
        }
        let Ok(m) = entry.metadata() else { continue };
        if regular(&m)
            && m.modified()
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|d| d >= Duration::from_secs(7 * 86400))
        {
            match fs::remove_file(&p) {
                Ok(()) => log::info!("removed expired update cache, bytes={}", m.len()),
                Err(e) => log::warn!("expired update retained: {:?}", e.kind()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_copy_and_write_keep_previous_files() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        save(&a, b"original").unwrap();
        assert_eq!(
            copy_verified(&a, &b, 15).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert!(
            write_atomic(&a, |f| {
                f.write_all(b"incomplete")?;
                Err(io::Error::other("disk full"))
            })
            .is_err()
        );
        assert_eq!(fs::read(&a).unwrap(), b"original");
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
        copy_verified(&a, &b, 8).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read(b).unwrap(), b"original");
    }

    #[test]
    fn roots_copy_conflicts_and_update_age() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path();
        let old = home.join("legacy");
        let mut paths = Paths::resolve(home, Some(old.clone()), None).unwrap();
        assert_eq!(paths.root, home.join("data"));
        save(&old.join("settings.json"), b"old").unwrap();
        save(&old.join("ocr/lang/one"), b"model").unwrap();
        save(&old.join("user.png"), b"export").unwrap();
        save(&paths.settings(), b"new").unwrap();
        paths.migrate().unwrap();
        assert_eq!(fs::read(paths.settings()).unwrap(), b"new");
        assert_eq!(fs::read(old.join("settings.json")).unwrap(), b"old");
        assert_eq!(fs::read(paths.ocr().join("lang/one")).unwrap(), b"model");
        assert!(old.join("user.png").is_file());
        paths.root = old.join("ocr/bad");
        fs::create_dir_all(&paths.root).unwrap();
        assert!(paths.migrate().is_err());
        let blocked = home.join("blocked");
        save(&blocked, b"x").unwrap();
        assert!(Paths::resolve(home, Some(old.clone()), Some(&blocked)).is_err());
        assert!(Paths::resolve(&blocked, Some(old), None).unwrap().fallback);
        let age = Duration::from_secs(86400 * 7);
        let dir = home.join("updates");
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for n in ["a.EXE", "b.Part", "c.zip"] {
            let file = dir.join(n);
            save(&file, b"x").unwrap();
            File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(now)
                .unwrap();
        }
        cleanup_updates(&dir, now + age - Duration::from_secs(1));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        cleanup_updates(&dir, now + age);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
}
