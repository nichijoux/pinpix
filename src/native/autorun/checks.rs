use super::*;
struct Disposable(String);
impl Drop for Disposable {
    fn drop(&mut self) {
        let _ = CURRENT_USER.remove_tree(&self.0);
    }
}
#[test]
fn missing_empty_replacement_type_and_delete_leave_other_values_alone() {
    let disposable = Disposable(format!(
        r"Software\PinPixRustTest-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let path = &disposable.0;
    assert!(CURRENT_USER.open(path).is_err());
    assert_eq!(command(path).unwrap(), "");
    set(path, None).unwrap();
    assert!(CURRENT_USER.open(path).is_err());
    let key = CURRENT_USER.create(path).unwrap();
    key.set_string("Unrelated", "preserve").unwrap();
    assert_eq!(command(path).unwrap(), "");
    assert!(key.get_string("PinPix").is_err());
    key.set_string("PinPix", "").unwrap();
    assert!(command(path).unwrap().is_empty());
    for p in [
        Path::new(r"安装 位置\PinPix.exe"),
        Path::new(r"C:\Program Files\Second\PinPix.exe"),
    ] {
        set(path, Some(p)).unwrap();
        let quoted = format!("\"{}\"", std::path::absolute(p).unwrap().display());
        assert_eq!(command(path).unwrap(), quoted);
        assert_eq!(key.get_string("PinPix").unwrap(), quoted);
        assert_eq!(key.get_string("Unrelated").unwrap(), "preserve");
    }
    key.set_u32("PinPix", 42).unwrap();
    assert!(command(path).is_err());
    set(path, None).unwrap();
    set(path, None).unwrap();
    assert_eq!(command(path).unwrap(), "");
    assert!(key.get_u32("PinPix").is_err());
    assert_eq!(key.get_string("Unrelated").unwrap(), "preserve");
}
