//! The shell dialog owns its STA. Its modal message loop must not re-enter
//! GPUI with an App or a view borrowed by an input handler.
use crate::task::{Cancel, Jobs};
use anyhow::{Result, ensure};
use std::cell::RefCell;
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::*,
        UI::{
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::{IsWindow, KillTimer, SetTimer},
        },
    },
    core::{HRESULT, HSTRING, PCWSTR},
};

thread_local! {
    static OPEN:RefCell<Option<(IFileDialog,Cancel)>>=const{RefCell::new(None)};
}
// Show pumps messages on the picker STA. Call Close there, never by
// borrowing the COM object from the GPUI thread.
unsafe extern "system" fn cancel_on_exit(_: HWND, _: u32, _: usize, _: u32) {
    let picker = OPEN.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|(_, stop)| stop.stopped())
            .map(|(d, _)| d.clone())
    });
    if let Some(dialog) = picker {
        let _ = unsafe { dialog.Close(HRESULT::from_win32(1223)) };
    }
}
struct Timer(usize);
impl Drop for Timer {
    fn drop(&mut self) {
        let _ = unsafe { KillTimer(None, self.0) };
        OPEN.with(|slot| slot.take());
    }
}

pub enum Kind {
    Folder,
    Open,
    Save,
}
pub struct Dialog {
    pub title: String,
    pub directory: PathBuf,
    pub filename: String,
    pub extension: String,
    pub kind: Kind,
}
impl Dialog {
    pub fn folder(title: String, directory: PathBuf) -> Self {
        Self {
            title,
            directory,
            filename: String::new(),
            extension: String::new(),
            kind: Kind::Folder,
        }
    }
    pub fn open(title: String, directory: PathBuf, ext: &str) -> Self {
        Self {
            kind: Kind::Open,
            extension: ext.into(),
            ..Self::folder(title, directory)
        }
    }
    pub fn save(title: String, directory: PathBuf, filename: String, ext: &str) -> Self {
        Self {
            kind: Kind::Save,
            filename,
            ..Self::open(title, directory, ext)
        }
    }
    pub fn show(self, owner: HWND) -> async_channel::Receiver<Result<Option<PathBuf>>> {
        self.show_tracked(owner, &Jobs::default())
    }
    pub fn show_tracked(
        self,
        owner: HWND,
        jobs: &Jobs,
    ) -> async_channel::Receiver<Result<Option<PathBuf>>> {
        let (tx, rx) = async_channel::bounded(1);
        let owner = owner.0 as usize;
        let cancel = Cancel::default();
        let lease = jobs.start(cancel.clone());
        let failed = tx.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("file-picker".into())
            .spawn(move || {
                let _lease = lease;
                let _ = tx.send_blocking(self.choose(HWND(owner as _), cancel));
            })
        {
            let _ = failed.try_send(Err(e.into()));
        }
        rx
    }
    // Keep the filter strings alive until the picker is released. Dialogs
    // are always created and used on the same initialized STA.
    fn prepare(&self) -> Result<(IFileDialog, HSTRING, HSTRING)> {
        unsafe {
            let cls = match self.kind {
                Kind::Save => &FileSaveDialog,
                _ => &FileOpenDialog,
            };
            let dialog: IFileDialog = CoCreateInstance(cls, None, CLSCTX_INPROC_SERVER)?;
            let kind = match self.kind {
                Kind::Save => FOS_OVERWRITEPROMPT,
                Kind::Open => FOS_FILEMUSTEXIST,
                Kind::Folder => FOS_PICKFOLDERS,
            };
            dialog.SetOptions(
                dialog.GetOptions()?
                    | kind
                    | FOS_FORCEFILESYSTEM
                    | FOS_NOCHANGEDIR
                    | FOS_PATHMUSTEXIST,
            )?;
            dialog.SetTitle(&HSTRING::from(&self.title))?;
            // A configured save folder may be remote. Keep creation and
            // shell lookup together on the dialog thread.
            if matches!(self.kind, Kind::Save) && !self.directory.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(&self.directory);
            }
            if self.directory.is_dir() {
                let folder: IShellItem =
                    SHCreateItemFromParsingName(&HSTRING::from(self.directory.as_path()), None)?;
                dialog.SetFolder(&folder)?;
            }
            if !self.filename.is_empty() {
                dialog.SetFileName(&HSTRING::from(&self.filename))?;
            }
            let pattern = HSTRING::from(format!("*.{}", self.extension));
            let desc = HSTRING::from(format!("{} ({pattern})", self.extension.to_uppercase()));
            if !self.extension.is_empty() {
                dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: PCWSTR(desc.as_ptr()),
                    pszSpec: PCWSTR(pattern.as_ptr()),
                }])?;
                dialog.SetDefaultExtension(&HSTRING::from(&self.extension))?;
            }
            Ok((dialog, pattern, desc))
        }
    }
    fn choose(self, owner: HWND, cancel: Cancel) -> Result<Option<PathBuf>> {
        if cancel.stopped() {
            return Ok(None);
        }
        let _sta = super::apartment(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)?;
        unsafe {
            let (dialog, _filter, _description) = self.prepare()?;
            ensure!(IsWindow(Some(owner)).as_bool(), "dialog owner closed");
            if cancel.stopped() {
                return Ok(None);
            }
            let id = SetTimer(None, 0, 100, Some(cancel_on_exit));
            ensure!(id != 0, "cannot register dialog shutdown callback");
            let _timer = Timer(id);
            OPEN.with(|slot| slot.replace(Some((dialog.clone(), cancel))));
            if let Err(e) = dialog.Show(Some(owner)) {
                if e.code() == HRESULT::from_win32(1223) {
                    return Ok(None);
                }
                return Err(e.into());
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_hstring();
            CoTaskMemFree(Some(name.0.cast()));
            Ok(Some(PathBuf::from(path.to_os_string())))
        }
    }
}

#[cfg(test)]
mod contract;
