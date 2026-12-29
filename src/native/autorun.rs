use std::path::Path;
use windows_core::{HRESULT, Result};
use windows_registry::CURRENT_USER;
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
fn missing<T: Default>(r: Result<T>) -> Result<T> {
    match r {
        Err(e) if e.code() == HRESULT::from_win32(2) => Ok(T::default()),
        _ => r,
    }
}
fn command(path: &str) -> Result<String> {
    missing(CURRENT_USER.open(path).and_then(|k| k.get_string("PinPix")))
}
fn set(path: &str, exe: Option<&Path>) -> Result<()> {
    if let Some(exe) = exe {
        let exe = std::path::absolute(exe).map_err(|err| {
            windows_core::Error::from(HRESULT::from_win32(err.raw_os_error().unwrap_or(87) as u32))
        })?;
        CURRENT_USER
            .create(path)?
            .set_string("PinPix", format!("\"{}\"", exe.display()))
    } else {
        missing(
            CURRENT_USER
                .options()
                .write()
                .open(path)
                .and_then(|k| k.remove_value("PinPix")),
        )
    }
}
pub fn enabled() -> Result<bool> {
    command(RUN).map(|s| !s.is_empty())
}
pub fn update(enabled: bool) -> anyhow::Result<()> {
    let exe = enabled.then(std::env::current_exe).transpose()?;
    Ok(set(RUN, exe.as_deref())?)
}

#[cfg(test)]
mod checks;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quoted_command_in_disposable_key() {
        let path = format!(
            r"Software\PinPixRustTest-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        );
        assert!(command(&path).unwrap().is_empty());
        let exe = Path::new(r"C:\模拟 安装\PinPix.exe");
        set(&path, Some(exe)).unwrap();
        assert_eq!(command(&path).unwrap(), r#""C:\模拟 安装\PinPix.exe""#);
        set(&path, None).unwrap();
        set(&path, None).unwrap();
        let k = CURRENT_USER.create(&path).unwrap();
        k.set_u32("PinPix", 1).unwrap();
        assert!(command(&path).is_err());
        drop(k);
        CURRENT_USER.remove_tree(&path).unwrap();
    }
}
