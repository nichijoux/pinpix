//! Configure the actual system dialogs in a private STA without entering
//! Show or asking for a result. No user file or recent-item path is opened.
use super::*;
use windows::{
    Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
    core::Interface,
};

#[test]
fn windows_picker_classes_flags_and_unicode_name_before_show() {
    std::thread::spawn(|| unsafe {
        let tid = GetCurrentThreadId();
        let prev = GetThreadDesktop(tid).unwrap();
        let desktop = CreateDesktopW(
            &HSTRING::from(format!("PinPixPicker-{}-{tid}", std::process::id())),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            0x01ff,
            None,
        )
        .unwrap();
        SetThreadDesktop(desktop).unwrap();
        // Match the app's dedicated picker thread. Shell controls can keep
        // hidden helper HWNDs alive until the owning STA thread has exited.
        let private = desktop.0 as usize;
        std::thread::spawn(move || {
            SetThreadDesktop(HDESK(private as _)).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("本地 目录");
            std::fs::create_dir(&folder).unwrap();
            let original = std::env::current_dir().unwrap();
            let apartment =
                crate::native::apartment(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                    .unwrap();
            let save_dir = dir.path().join("新建").join("导出");
            let mut selected = vec![
                Dialog::save("保存".into(), save_dir.clone(), "截图.png".into(), "png"),
                Dialog::open("载入".into(), folder.clone(), "json"),
                Dialog::folder("选择文件夹".into(), folder.clone()),
            ];
            for ext in [
                "png", "jpg", "webp", "pdf", "gif", "mp4", "apng", "md", "docx", "xlsx", "csv",
                "json",
            ] {
                selected.push(Dialog::save(
                    "保存结果".into(),
                    folder.clone(),
                    format!("图像 与文本.{ext}"),
                    ext,
                ));
            }
            for expected in selected {
                let (d, pattern, desc) = expected.prepare().unwrap();
                let flags = d.GetOptions().unwrap();
                assert!(flags.contains(FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR | FOS_PATHMUSTEXIST));
                match expected.kind {
                    Kind::Folder => {
                        assert!(d.cast::<IFileOpenDialog>().is_ok());
                        assert!(flags.contains(FOS_PICKFOLDERS));
                    }
                    Kind::Open => {
                        assert!(d.cast::<IFileOpenDialog>().is_ok());
                        assert!(!flags.contains(FOS_PICKFOLDERS));
                        assert!(flags.contains(FOS_FILEMUSTEXIST));
                    }
                    Kind::Save => {
                        assert!(d.cast::<IFileSaveDialog>().is_ok());
                        assert!(flags.contains(FOS_OVERWRITEPROMPT));
                        let name = d.GetFileName().unwrap();
                        let value = name.to_hstring();
                        CoTaskMemFree(Some(name.0.cast()));
                        assert_eq!(value.to_string_lossy(), expected.filename);
                    }
                }
                if !expected.extension.is_empty() {
                    assert_eq!(
                        pattern.to_string_lossy(),
                        format!("*.{}", expected.extension)
                    );
                    assert_eq!(
                        desc.to_string_lossy(),
                        format!(
                            "{} (*.{})",
                            expected.extension.to_uppercase(),
                            expected.extension
                        )
                    );
                }
                assert!(OPEN.with_borrow(Option::is_none));
            }
            assert_eq!(std::env::current_dir().unwrap(), original);
            assert!(save_dir.is_dir());
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
            drop(apartment);
        })
        .join()
        .unwrap();
        SetThreadDesktop(prev).unwrap();
        CloseDesktop(desktop).unwrap();
    })
    .join()
    .unwrap();
}
