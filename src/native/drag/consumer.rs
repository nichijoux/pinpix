//! Use the system Shell's file-list consumer with only our own IDataObject.
//! No clipboard, global input, Explorer window or active drag loop.
use super::*;
use crate::history::{History, encode};
use image::{Rgba, RgbaImage};
use std::{fs, sync::Arc};
use windows::{
    Win32::{
        System::StationsAndDesktops::*,
        UI::Shell::{IShellItemArray, SHCreateShellItemArrayFromDataObject, SIGDN_FILESYSPATH},
    },
    core::{HSTRING, PCWSTR},
};

struct Ole;
impl Drop for Ole {
    fn drop(&mut self) {
        unsafe { OleUninitialize() };
    }
}

fn file_from_shell(data: &IDataObject) -> PathBuf {
    unsafe {
        let items: IShellItemArray = SHCreateShellItemArrayFromDataObject(data).unwrap();
        assert_eq!(items.GetCount().unwrap(), 1);
        let first = items.GetItemAt(0).unwrap();
        let p = first.GetDisplayName(SIGDN_FILESYSPATH).unwrap();
        let text = p.to_string();
        CoTaskMemFree(Some(p.0.cast()));
        text.unwrap().into()
    }
}

fn consume() {
    unsafe { OleInitialize(None).unwrap() }
    let _ole = Ole;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("本地 图片");
    fs::create_dir(&root).unwrap();
    let pixels = RgbaImage::from_fn(71, 35, |x, y| Rgba([x as u8, y as u8, 15, (x * y) as u8]));
    let png = encode(&pixels).unwrap();
    let weak = Arc::downgrade(&png);
    let mut history = History::default();
    let entry = history.record(&pixels, png, "preview".into());
    let data: IDataObject = Transfer {
        entry,
        temp: root.clone(),
    }
    .into();
    let [file, raw] = formats();
    history.clear();
    assert!(weak.upgrade().is_some());

    unsafe {
        let list = data.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap();
        let mut out = [FORMATETC::default(); 3];
        let mut count = 0;
        assert_eq!(list.Next(&mut out, Some(&mut count)), S_FALSE);
        assert_eq!(count, 2);
        for (actual, expected) in out[..2].iter().zip([file, raw]) {
            assert_eq!(actual.cfFormat, expected.cfFormat);
            assert_eq!(actual.tymed, TYMED_HGLOBAL.0 as u32);
            assert_eq!(actual.lindex, -1);
            assert!(actual.ptd.is_null());
            assert_eq!(data.QueryGetData(actual), S_OK);
        }
        assert!(data.EnumFormatEtc(DATADIR_SET.0 as u32).is_err());
        assert_eq!(data.QueryGetData(std::ptr::null()), E_POINTER);
        for (invalid, code) in [
            (
                FORMATETC {
                    dwAspect: DVASPECT_ICON.0,
                    ..file
                },
                DV_E_DVASPECT,
            ),
            (FORMATETC { lindex: 2, ..file }, DV_E_LINDEX),
            (
                FORMATETC {
                    tymed: TYMED_ISTREAM.0 as u32,
                    ..raw
                },
                DV_E_TYMED,
            ),
        ] {
            assert_eq!(data.QueryGetData(&invalid), code);
            assert_eq!(data.GetData(&invalid).err().unwrap().code(), code);
        }
        let mut canonical = FORMATETC::default();
        assert_eq!(
            data.GetCanonicalFormatEtc(&file, &mut canonical),
            DATA_S_SAMEFORMATETC
        );
        assert!(canonical.ptd.is_null());
        let source: IDropSource = Source.into();
        assert_eq!(
            source.GiveFeedback(DROPEFFECT_COPY),
            DRAGDROP_S_USEDEFAULTCURSORS
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        // A blocked file target must leave the in-memory representation usable.
        let blocked = root.join("PinPix-Drag");
        fs::write(&blocked, b"keep").unwrap();
        assert_eq!(data.GetData(&file).err().unwrap().code(), E_FAIL);
        let mut image = data.GetData(&raw).unwrap();
        ReleaseStgMedium(&mut image);
        assert_eq!(fs::read(&blocked).unwrap(), b"keep");
        fs::remove_file(blocked).unwrap();
    }

    let rendered = file_from_shell(&data);
    assert!(rendered.starts_with(root.join("PinPix-Drag")));
    assert_eq!(rendered.extension().unwrap(), "png");
    assert_eq!(
        fs::read(&rendered).unwrap(),
        weak.upgrade().unwrap().as_ref()
    );
    // The Shell can ask for files more than once, or after an old copy vanished.
    assert_eq!(file_from_shell(&data), rendered);
    fs::remove_file(&rendered).unwrap();
    assert_eq!(file_from_shell(&data), rendered);
    drop(data);
    assert!(weak.upgrade().is_none());
    let image = image::open(&rendered).unwrap().into_rgba8();
    assert_eq!(image, pixels);
    fs::remove_file(&rendered).unwrap();
    assert_eq!(fs::read_dir(root.join("PinPix-Drag")).unwrap().count(), 0);
}

#[test]
fn shell_reads_delayed_file_and_retries_after_blocked_or_missing_destination() {
    let desk = unsafe {
        CreateDesktopW(
            &HSTRING::from(format!("PinPixDrop-{}", std::process::id())),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x01ff,
            None,
        )
    }
    .unwrap();
    let value = desk.0 as usize;
    let result = std::thread::spawn(move || {
        unsafe {
            SetThreadDesktop(HDESK(value as _)).unwrap();
        }
        consume();
    })
    .join();
    unsafe { CloseDesktop(desk).unwrap() };
    result.unwrap()
}
