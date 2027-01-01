use super::*;
use std::os::windows::io::AsRawHandle;
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW},
};

fn path(handle: HANDLE) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, FILE_NAME_NORMALIZED) } as usize;
    (n != 0 && n < buf.len()).then(|| PathBuf::from(crate::native::from_wide(&buf)))
}

fn spill(stack: &mut Restore, temp: &Path) -> (HANDLE, PathBuf) {
    stack
        .push(
            Payload::Image {
                base: Arc::new(RgbaImage::new(1, 1)),
                original: Some(Arc::from(&b"invalid PNG"[..])),
            },
            Transform::default(),
            temp,
        )
        .unwrap();
    stack.enforce(temp, 0);
    let Snapshot::Spilled(f, _) = &stack.stack.back().unwrap().0 else {
        panic!("did not spill")
    };
    let handle = HANDLE(f.as_raw_handle());
    let file = path(handle).expect("open scratch file");
    assert_eq!(file.parent().unwrap(), temp.canonicalize().unwrap());
    (handle, file)
}
fn closed((handle, file): (HANDLE, PathBuf)) {
    // Other parallel Windows tests can reuse a HANDLE value immediately.
    assert_ne!(path(handle).as_ref(), Some(&file));
    assert!(matches!(fs::metadata(file),Err(e) if e.kind()==io::ErrorKind::NotFound));
}
#[test]
fn eviction_decode_failure_and_drop_close_and_unlink_scratch_files() {
    let d = tempfile::tempdir().unwrap();
    let mut r = Restore::default();
    let first = spill(&mut r, d.path());
    for n in 0..11 {
        r.push(Payload::Text(n.to_string()), Transform::default(), d.path())
            .unwrap()
    }
    assert_eq!(r.len(), 12);
    assert_eq!(path(first.0).as_ref(), Some(&first.1));
    let last = spill(&mut r, d.path());
    closed(first);
    assert!(r.pop().is_err());
    closed(last);
    assert_eq!(r.len(), 11);
    let remaining = spill(&mut r, d.path());
    drop(r);
    closed(remaining);
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
}
#[test]
fn card_restore_is_lifo_and_rebuilds_defaults() {
    let d = tempfile::tempdir().unwrap();
    let mut r = Restore::default();
    for card in [
        Payload::Text("内容".into()),
        Payload::File("一.png".into()),
        Payload::Color([0x12, 0x34, 0x56]),
    ] {
        r.push(
            card,
            Transform {
                rotation: 90,
                opacity: 0.6,
                scale: 2.,
                ..Default::default()
            },
            d.path(),
        )
        .unwrap()
    }
    let mut next = || {
        let (card, t) = r.pop().unwrap().unwrap();
        assert_eq!(t, card.initial());
        card
    };
    assert!(matches!(next(), Payload::Color([18, 52, 86])));
    assert!(matches!(next(),Payload::File(f) if f==Path::new("一.png")));
    assert!(matches!(next(),Payload::Text(t) if t=="内容"));
    assert!(r.pop().unwrap().is_none());
}
