//! The shell dialog owns its STA. Its modal message loop must not re-enter
//! GPUI with an App or a view borrowed by an input handler.
use anyhow::{Result, ensure};
use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::*,
        UI::{
            Shell::{Common::COMDLG_FILTERSPEC, *},
            WindowsAndMessaging::IsWindow,
        },
    },
    core::{HRESULT, HSTRING, PCWSTR},
};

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
            title,
            directory,
            filename: String::new(),
            extension: ext.into(),
            kind: Kind::Open,
        }
    }
    pub fn save(title: String, directory: PathBuf, filename: String, ext: &str) -> Self {
        Self {
            title,
            directory,
            filename,
            extension: ext.into(),
            kind: Kind::Save,
        }
    }
    pub fn show(self, owner: HWND) -> async_channel::Receiver<Result<Option<PathBuf>>> {
        let (tx, rx) = async_channel::bounded(1);
        let owner = owner.0 as usize;
        let _ = std::thread::Builder::new()
            .name("file-picker".into())
            .spawn(move || {
                let _ = tx.send_blocking(self.choose(HWND(owner as _)));
            });
        rx
    }
    fn choose(self, owner: HWND) -> Result<Option<PathBuf>> {
        struct Sta;
        impl Drop for Sta {
            fn drop(&mut self) {
                unsafe {
                    CoUninitialize();
                }
            }
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let _sta = Sta;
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
            ensure!(IsWindow(Some(owner)).as_bool(), "dialog owner closed");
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
