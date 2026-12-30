//! In-place self-updater for portable single-file builds and launcher for
//! NSIS installers. Runs before single-instance locking on helper flags.
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io,
    os::windows::{ffi::OsStringExt, io::AsRawHandle},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::Threading::{
            CreateEventW, EVENT_MODIFY_STATE, OpenEventW, OpenProcess, PROCESS_NAME_FORMAT,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
            SetEvent, WaitForMultipleObjects, WaitForSingleObject,
        },
    },
    core::{HSTRING, Owned, PWSTR},
};

pub const APPLY_FLAG: &str = "--pinpix-apply-update";
pub const CLEANUP_FLAG: &str = "--pinpix-cleanup-update";
const ATTEMPT_ENV: &str = "PINPIX_UPDATE_ATTEMPT";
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
    let mut args = args.into_iter().skip(1);
    let (Some(flag), Some(first), Some(second), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        return Action::None;
    };
    if first.is_empty() || second.is_empty() {
        return Action::None;
    }
    if flag == APPLY_FLAG
        && let Some(pid) = first.to_str().and_then(|s| s.parse::<u32>().ok())
        && pid != 0
    {
        return Action::Apply {
            pid,
            target: second.into(),
        };
    }
    if flag == CLEANUP_FLAG {
        return Action::Cleanup {
            staged: first.into(),
            backup: second.into(),
        };
    }
    Action::None
}

fn ready_event(pid: u32, attempt: u32) -> HSTRING {
    HSTRING::from(format!(r"Local\PinPix.Update.Ready.{pid}.{attempt}"))
}

pub(super) fn current_mode() -> InstallMode {
    env::current_exe()
        .map(|exe| detect_mode(&exe))
        .unwrap_or(InstallMode::Portable)
}

fn detect_mode(exe: &Path) -> InstallMode {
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
    if dir.join("uninstall.exe").is_file()
        || registry_dir.is_some_and(|installed| same_dir(dir, installed))
    {
        InstallMode::Installer
    } else {
        InstallMode::Portable
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

pub fn launch_upgrade(downloaded: &Path, mode: InstallMode) -> Result<()> {
    match mode {
        InstallMode::Installer => {
            Command::new(downloaded)
                .spawn()
                .context("无法启动新版安装程序")?;
        }
        InstallMode::Portable => {
            // Keep the current instance alive until the helper has opened it
            // and staged the replacement. Slow starts must not race app exit.
            let pid = std::process::id();
            static NEXT_ATTEMPT: AtomicU32 = AtomicU32::new(1);
            let attempt = NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed);
            let event = ready_event(pid, attempt);
            let ready = unsafe { Owned::new(CreateEventW(None, true, false, &event)?) };
            let child = Command::new(downloaded)
                .env(ATTEMPT_ENV, attempt.to_string())
                .arg(APPLY_FLAG)
                .arg(pid.to_string())
                .arg(env::current_exe()?)
                .spawn()
                .context("无法启动便携版更新程序")?;
            let handles = [*ready, HANDLE(child.as_raw_handle())];
            match unsafe { WaitForMultipleObjects(&handles, false, 15_000) } {
                WAIT_OBJECT_0 => {}
                WAIT_TIMEOUT => bail!("等待更新程序就绪超时，原程序仍在运行"),
                _ => bail!("更新程序准备失败，请检查程序目录的写入权限和剩余空间"),
            }
        }
    }
    Ok(())
}

fn previous_process(pid: u32, target: &Path) -> Result<Owned<HANDLE>> {
    ensure!(pid != 0 && pid != std::process::id(), "无效的旧进程");
    let process = unsafe {
        Owned::new(OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )?)
    };
    let mut buf = vec![0; 32_768];
    let mut len = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            *process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )?;
    }
    let image = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
    ensure!(
        fs::canonicalize(image)? == fs::canonicalize(target)?,
        "旧进程和更新目标不一致"
    );
    Ok(process)
}

fn wait_for_exit(process: HANDLE, pid: u32) -> Result<()> {
    // Older clients quit independently. For new clients the event must
    // still exist, so a timed-out helper cannot approve a later retry.
    if let Ok(attempt) = env::var(ATTEMPT_ENV) {
        let name = ready_event(pid, attempt.parse()?);
        let event = unsafe { Owned::new(OpenEventW(EVENT_MODIFY_STATE, false, &name)?) };
        unsafe { SetEvent(*event)? };
    }
    match unsafe { WaitForSingleObject(process, 15_000) } {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => bail!("原程序未在规定时间内退出，已停止更新"),
        _ => Err(io::Error::last_os_error()).context("等待原程序退出失败"),
    }
}

fn is_regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| crate::storage::regular(&m))
}

const NONCE_LEN: usize = 12;

fn temp_prefix(target: &Path) -> OsString {
    let mut prefix = target.file_name().unwrap_or_default().to_os_string();
    prefix.push(".pinpix-");
    prefix
}

fn stage_copy(source: &Path, target: &Path, suffix: &str) -> Result<tempfile::TempPath> {
    let mut input = File::open(source).context("无法读取程序文件")?;
    let mut temp = tempfile::Builder::new()
        .prefix(&temp_prefix(target))
        .rand_bytes(NONCE_LEN)
        .suffix(suffix)
        .tempfile_in(target.parent().context("无效的程序目录")?)?;
    let len = input.metadata()?.len();
    ensure!(
        len > 0 && io::copy(&mut input, &mut temp)? == len,
        "程序文件不完整"
    );
    temp.as_file().sync_all()?;
    Ok(temp.into_temp_path())
}

fn commit(mut staged: tempfile::TempPath, target: &Path) -> io::Result<()> {
    // Windows may briefly retain the image lock after the process exits.
    let mut retries = 29;
    loop {
        match staged.persist(target) {
            Ok(()) => return Ok(()),
            Err(err) if retries > 0 && matches!(err.error.raw_os_error(), Some(5 | 32 | 33)) => {
                retries -= 1;
                staged = err.path;
                thread::sleep(Duration::from_millis(100));
            }
            Err(err) => return Err(err.error),
        }
    }
}

/// Neither staging nor backing up the old binary removes its directory entry.
/// The final rename replaces it in one step, even on a portable drive.
pub(crate) fn replace_executable(
    source: &Path,
    target: &Path,
    wait: impl FnOnce() -> Result<()>,
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<()> {
    ensure!(is_regular_file(source), "新版本文件无效或不存在");
    ensure!(
        is_regular_file(target)
            && target
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe")),
        "目标程序路径无效"
    );
    ensure!(
        fs::canonicalize(source)? != fs::canonicalize(target)?,
        "新旧程序路径相同，无法自替换"
    );

    let staged = stage_copy(source, target, ".new")?;
    let mut backup = staged.with_extension("bak");
    if fs::hard_link(target, &backup).is_err() {
        // Removable drives may not support hard links.
        backup = stage_copy(target, target, ".bak")?.keep()?;
    }
    if let Err(err) = wait().and_then(|()| commit(staged, target).context("无法替换原程序"))
    {
        let _ = fs::remove_file(&backup);
        return Err(err);
    }
    if let Err(err) = launch(&backup) {
        // Never delete the current executable before the rollback succeeds.
        fs::rename(&backup, target).with_context(|| {
            format!(
                "启动新版程序失败（{err}），自动恢复失败，原程序保存在 {}",
                backup.display()
            )
        })?;
        return Err(err).context("启动新版程序失败，已自动回滚");
    }
    Ok(())
}

fn is_package_path(path: &Path, updates: &Path) -> bool {
    path.is_absolute()
        && path
            .file_name()
            .and_then(|f| f.to_str())
            .is_some_and(|name| InstallMode::Portable.accepts(name, crate::VERSION, super::ARCH))
        && path
            .parent()
            .is_some_and(|parent| same_dir(parent, updates))
}

pub fn run_apply(pid: u32, target: &Path) -> Result<()> {
    let source = env::current_exe().context("无法获取当前更新程序路径")?;
    let previous = previous_process(pid, target)?;
    let updates = crate::storage::Paths::for_executable(target)?.updates();
    ensure!(
        is_package_path(&source, &updates) && detect_mode(target) == InstallMode::Portable,
        "更新包或目标程序与便携版不匹配"
    );
    replace_executable(
        &source,
        target,
        || wait_for_exit(*previous, pid),
        |backup| {
            Command::new(target)
                .env_remove(ATTEMPT_ENV)
                .arg(CLEANUP_FLAG)
                .arg(&source)
                .arg(backup)
                .spawn()
                .map(|_| ())
        },
    )
}

pub(crate) fn valid_cleanup(target: &Path, updates: &Path, staged: &Path, backup: &Path) -> bool {
    let Some(name) = backup.file_name() else {
        return false;
    };
    let prefix = temp_prefix(target);
    let Some(nonce) = name
        .as_encoded_bytes()
        .strip_prefix(prefix.as_encoded_bytes())
        .and_then(|rest| rest.strip_suffix(b".bak"))
    else {
        return false;
    };
    nonce.len() == NONCE_LEN
        && nonce.iter().all(u8::is_ascii_alphanumeric)
        && backup.is_absolute()
        && backup
            .parent()
            .zip(target.parent())
            .is_some_and(|(a, b)| same_dir(a, b))
        && is_regular_file(backup)
        && is_package_path(staged, updates)
        && is_regular_file(staged)
}

pub fn spawn_cleanup(staged: PathBuf, backup: PathBuf, updates: &Path) -> bool {
    let Ok(target) = env::current_exe() else {
        return false;
    };
    if !valid_cleanup(&target, updates, &staged, &backup) {
        return false;
    }
    thread::Builder::new()
        .name("update-cleanup".into())
        .spawn(move || {
            // Once a file is gone, never retry that name against a later download.
            let mut pending = vec![staged, backup];
            for _ in 0..25 {
                pending.retain(|path| is_regular_file(path) && fs::remove_file(path).is_err());
                if pending.is_empty() {
                    break;
                }
                thread::sleep(Duration::from_millis(150));
            }
        })
        .is_ok()
}
