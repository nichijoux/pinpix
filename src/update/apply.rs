//! In-place self-updater for portable single-file builds and launcher for
//! NSIS installers. Runs before single-instance locking on helper flags.
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};
use windows::Win32::{
    Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

pub const APPLY_FLAG: &str = "--pinpix-apply-update";
pub const CLEANUP_FLAG: &str = "--pinpix-cleanup-update";
const UNINSTALL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\app.pinpix.capture";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InstallMode {
    #[default]
    Installer,
    Portable,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Apply { pid: u32, target: PathBuf },
    Cleanup { staged: PathBuf, backup: PathBuf },
}

pub fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> Action {
    let list: Vec<OsString> = args.into_iter().skip(1).collect();
    if list.len() == 3 && list[0] == APPLY_FLAG {
        if let Some(pid) = list[1].to_str().and_then(|s| s.parse::<u32>().ok())
            && !list[2].is_empty()
        {
            return Action::Apply {
                pid,
                target: PathBuf::from(&list[2]),
            };
        }
    } else if list.len() == 3 && list[0] == CLEANUP_FLAG {
        return Action::Cleanup {
            staged: PathBuf::from(&list[1]),
            backup: PathBuf::from(&list[2]),
        };
    }
    Action::None
}

pub fn current_mode() -> InstallMode {
    env::current_exe()
        .map(|exe| detect_mode(&exe))
        .unwrap_or(InstallMode::Portable)
}

pub fn detect_mode(exe: &Path) -> InstallMode {
    let reg = windows_registry::CURRENT_USER
        .open(UNINSTALL_KEY)
        .and_then(|k| k.get_string("InstallLocation"))
        .ok()
        .map(PathBuf::from);
    detect_mode_with(exe, reg.as_deref())
}

pub(crate) fn detect_mode_with(exe: &Path, registry_dir: Option<&Path>) -> InstallMode {
    let Some(dir) = exe.parent() else {
        return InstallMode::Portable;
    };
    if dir.join("uninstall.exe").is_file() {
        return InstallMode::Installer;
    }
    if let Some(installed) = registry_dir
        && same_dir(dir, installed)
    {
        return InstallMode::Installer;
    }
    InstallMode::Portable
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase()
    };
    let (na, nb) = (norm(a), norm(b));
    !na.is_empty() && na == nb
}

pub fn launch_upgrade(
    downloaded: &Path,
    asset_kind: InstallMode,
    current_exe: &Path,
    pid: u32,
) -> Result<()> {
    match asset_kind {
        InstallMode::Installer => {
            Command::new(downloaded)
                .spawn()
                .context("无法启动新版安装程序")?;
        }
        InstallMode::Portable => {
            Command::new(downloaded)
                .arg(APPLY_FLAG)
                .arg(pid.to_string())
                .arg(current_exe)
                .spawn()
                .context("无法启动便携版更新程序")?;
        }
    }
    Ok(())
}

fn wait_for_exit(pid: u32, timeout_ms: u32) {
    if pid == 0 || pid == std::process::id() {
        return;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return;
        };
        let status = WaitForSingleObject(handle, timeout_ms);
        let _ = CloseHandle(handle);
        if status != WAIT_OBJECT_0 && status != WAIT_TIMEOUT {
            thread::sleep(Duration::from_millis(300));
        }
    }
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && (m.file_attributes() & 0x400) == 0)
}

fn backup_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".bak");
    target.with_file_name(name)
}

fn staging_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    target.with_file_name(name)
}

/// Replace `target` with `source` using a backup + staged copy so any I/O
/// failure rolls back the previous binary cleanly.
pub(crate) fn replace_executable(source: &Path, target: &Path) -> Result<PathBuf> {
    ensure!(is_regular_file(source), "新版本文件无效或不存在");
    ensure!(
        is_regular_file(target)
            && target
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe")),
        "目标程序路径无效"
    );
    let src_canon = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let dst_canon = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    ensure!(src_canon != dst_canon, "新旧程序路径相同，无法自替换");

    let staged = staging_path(target);
    let backup = backup_path(target);
    let _ = fs::remove_file(&staged);
    let _ = fs::remove_file(&backup);

    // Stage the full copy on the destination volume before touching target.
    {
        let mut reader = File::open(source).context("无法读取新版本文件")?;
        let mut writer = File::create(&staged).context("无法写入临时更新文件")?;
        let expected = reader.metadata()?.len();
        let copied = io::copy(&mut reader, &mut writer)?;
        if copied != expected {
            let _ = fs::remove_file(&staged);
            bail!("写入新版本文件不完整");
        }
        writer.sync_all()?;
    }

    // Rename the old executable aside (retrying briefly while Windows releases locks).
    let mut renamed = Err(io::Error::other("rename failed"));
    for _ in 0..30 {
        match fs::rename(target, &backup) {
            Ok(()) => {
                renamed = Ok(());
                break;
            }
            Err(e) => {
                renamed = Err(e);
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    if let Err(e) = renamed {
        let _ = fs::remove_file(&staged);
        return Err(e).context("原程序文件被占用，替换失败");
    }

    // Move staged binary into place; roll back backup immediately on any error.
    if let Err(e) = fs::rename(&staged, target) {
        let _ = fs::remove_file(&staged);
        let _ = fs::rename(&backup, target);
        return Err(e).context("无法提交新版本程序，已自动回滚");
    }
    Ok(backup)
}

pub fn run_apply(pid: u32, target: &Path) -> Result<()> {
    wait_for_exit(pid, 15_000);
    let source = env::current_exe().context("无法获取当前更新程序路径")?;
    let backup = replace_executable(&source, target)?;
    if let Err(e) = Command::new(target)
        .arg(CLEANUP_FLAG)
        .arg(&source)
        .arg(&backup)
        .spawn()
    {
        // Roll back if the replacement binary fails to launch.
        let _ = fs::remove_file(target);
        let _ = fs::rename(&backup, target);
        return Err(e).context("启动新版程序失败，已自动回滚");
    }
    Ok(())
}

pub fn spawn_cleanup(staged: PathBuf, backup: PathBuf) {
    let _ = thread::Builder::new()
        .name("update-cleanup".into())
        .spawn(move || {
            for _ in 0..25 {
                let mut pending = false;
                for path in [&staged, &backup] {
                    if path.as_os_str().is_empty() || !path.exists() {
                        continue;
                    }
                    if is_regular_file(path) && fs::remove_file(path).is_err() {
                        pending = true;
                    }
                }
                if !pending {
                    break;
                }
                thread::sleep(Duration::from_millis(150));
            }
        });
}
