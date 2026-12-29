//! Delayed OLE data object. GetData gives ownership of one new HGLOBAL
//! to the target per call. Requesting PNG never creates a temporary file.
mod shell;
use super::clipboard::{Block, png_format};
use crate::history::Entry;
use std::{cell::RefCell, os::windows::ffi::OsStrExt, path::PathBuf};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, DataExchange::RegisterClipboardFormatW, Ole::*, SystemServices::*},
        UI::{
            Input::KeyboardAndMouse::ReleaseCapture,
            Shell::{CFSTR_SHELLIDLIST, SHCreateStdEnumFmtEtc},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HRESULT, Ref, Result, implement},
};

fn format(id: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: id,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}
fn formats() -> [FORMATETC; 2] {
    [format(CF_HDROP.0), format(png_format() as u16)]
}

// Keep PNG and CF_HDROP as the two advertised choices. Windows Shell
// consumers can also request a derived ID list directly, without first
// enumerating formats. Queries must not create a file.
fn shell_id_list() -> u16 {
    unsafe { RegisterClipboardFormatW(CFSTR_SHELLIDLIST) as u16 }
}

#[implement(IDataObject)]
struct Transfer {
    entry: Entry,
    temp: PathBuf,
}
impl IDataObject_Impl for Transfer_Impl {
    fn QueryGetData(&self, ptr: *const FORMATETC) -> HRESULT {
        let Some(f) = (unsafe { ptr.as_ref() }) else {
            return E_POINTER;
        };
        if f.dwAspect != DVASPECT_CONTENT.0 {
            return DV_E_DVASPECT;
        }
        if f.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            return DV_E_TYMED;
        }
        if f.lindex != -1 {
            return DV_E_LINDEX;
        }
        if f.cfFormat == 0
            || (!formats().iter().any(|v| v.cfFormat == f.cfFormat)
                && f.cfFormat != shell_id_list())
        {
            return DV_E_FORMATETC;
        }
        S_OK
    }
    fn GetData(&self, ptr: *const FORMATETC) -> Result<STGMEDIUM> {
        self.QueryGetData(ptr).ok()?;
        let fmt = unsafe { (*ptr).cfFormat };
        let mem = if fmt == CF_HDROP.0 || fmt == shell_id_list() {
            let path = self
                .entry
                .materialize(&self.temp)
                .map_err(|_| windows_core::Error::from(E_FAIL))?;
            if fmt != CF_HDROP.0 {
                return shell::id_list(&path, &format(fmt));
            }
            let mut payload = vec![0u8; 20];
            // DROPFILES.pFiles=20, fWide=TRUE, double-null terminated list.
            payload[0] = 20;
            payload[16] = 1;
            payload.extend(
                path.as_os_str()
                    .encode_wide()
                    .chain([0, 0])
                    .flat_map(u16::to_le_bytes),
            );
            Block::copy(&payload)
        } else {
            Block::copy(&self.entry.png)
        }
        .map_err(|_| windows_core::Error::from(E_OUTOFMEMORY))?;
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 {
                hGlobal: mem.transfer(),
            },
            ..Default::default()
        })
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        if let Some(value) = unsafe { out.as_mut() } {
            value.ptd = std::ptr::null_mut()
        }
        DATA_S_SAMEFORMATETC
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, dir: u32) -> Result<IEnumFORMATETC> {
        if dir != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        unsafe { SHCreateStdEnumFmtEtc(&formats()) }
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}
#[implement(IDropSource)]
struct Source;
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.contains(MK_LBUTTON) {
            S_OK
        } else {
            DRAGDROP_S_DROP
        }
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}
pub(super) const MESSAGE: u32 = WM_APP + 0x43;
thread_local! {static QUEUED:RefCell<Option<Entry>>=const{RefCell::new(None)};}
pub fn enqueue(hwnd: HWND, entry: Entry) {
    QUEUED.with(|q| q.replace(Some(entry)));
    if unsafe { PostMessageW(Some(hwnd), MESSAGE, WPARAM(0), LPARAM(0)) }.is_err() {
        clear()
    }
}
pub(super) fn clear() {
    QUEUED.with(|q| q.take());
}
pub(super) fn dispatch() {
    // Run from the native message pump, after GPUI's input callback has
    // returned. DoDragDrop pumps nested messages on this same STA.
    let Some(entry) = QUEUED.with(|q| q.take()) else {
        return;
    };
    let data: IDataObject = Transfer {
        entry,
        temp: std::env::temp_dir(),
    }
    .into();
    let source: IDropSource = Source.into();
    unsafe {
        let _ = ReleaseCapture();
        let mut effect = DROPEFFECT_NONE;
        if DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect).is_err() {
            log::warn!("OLE drag failed");
        }
    }
}

#[cfg(test)]
mod consumer;
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        System::Memory::*,
        UI::Shell::{DragQueryFileW, HDROP},
    };
    #[test]
    fn lazy_ole_formats_outlive_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = crate::history::History::default();
        let img = image::RgbaImage::new(87, 21);
        let png = crate::history::encode(&img).unwrap();
        let entry = h.record(&img, png.clone(), "test".into());
        unsafe {
            OleInitialize(None).unwrap();
            let transfer: IDataObject = Transfer {
                entry,
                temp: dir.path().into(),
            }
            .into();
            h.clear();
            let [file, raw] = formats();
            assert!(transfer.EnumFormatEtc(DATADIR_GET.0 as u32).is_ok());
            assert_eq!(transfer.QueryGetData(&format(1)), DV_E_FORMATETC);
            let mut data = transfer.GetData(&raw).unwrap();
            let mem = data.u.hGlobal;
            let p = GlobalLock(mem);
            assert_eq!(
                std::slice::from_raw_parts(p.cast::<u8>(), png.len()),
                png.as_ref()
            );
            let _ = GlobalUnlock(mem);
            ReleaseStgMedium(&mut data);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
            let mut data = transfer.GetData(&file).unwrap();
            let mut name = [0; 512];
            assert_ne!(
                DragQueryFileW(HDROP(data.u.hGlobal.0), 0, Some(&mut name)),
                0
            );
            ReleaseStgMedium(&mut data);
            drop(transfer);
            let path = PathBuf::from(crate::native::from_wide(&name));
            assert!(path.starts_with(dir.path().join("PinPix-Drag")));
            assert_eq!(std::fs::read(path).unwrap(), png.as_ref());
            let src: IDropSource = Source.into();
            assert_eq!(src.QueryContinueDrag(true, MK_LBUTTON), DRAGDROP_S_CANCEL);
            assert_eq!(src.QueryContinueDrag(false, MK_LBUTTON), S_OK);
            assert_eq!(
                src.QueryContinueDrag(false, Default::default()),
                DRAGDROP_S_DROP
            );
            drop(src);
            OleUninitialize();
        }
    }
}
