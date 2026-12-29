//! Check what Windows loaded, not just the input to the resource compiler.
use windows::{Win32::System::LibraryLoader::*, core::PCWSTR};

#[test]
fn gui_resources_include_attributions_even_in_single_file_builds() {
    let notices = unsafe {
        let id = PCWSTR(std::ptr::without_provenance(101));
        let rcdata = PCWSTR(std::ptr::without_provenance(10));
        let info = FindResourceW(None, id, rcdata);
        assert!(!info.is_invalid());
        let n = SizeofResource(None, info);
        assert!(n > 0);
        let res = LoadResource(None, info).unwrap();
        let buf = LockResource(res);
        assert!(!buf.is_null());
        std::str::from_utf8(std::slice::from_raw_parts(buf.cast::<u8>(), n as usize)).unwrap()
    };
    for license in [
        include_str!("../resources/notices/lucide.txt"),
        include_str!("../resources/notices/gpui.txt"),
        include_str!("../resources/notices/gpui-component.txt"),
        include_str!("../resources/fixed-7x13.LICENSE"),
    ] {
        assert!(notices.contains(license.trim_end()));
    }
}
