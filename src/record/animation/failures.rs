use super::*;
use std::{fs, sync::Arc};
struct Short(usize);
impl Write for Short {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 += 1;
        Ok(bytes.len() - 1)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[test]
fn short_write_and_bad_frames_do_not_replace_a_destination() {
    let good = Arc::new(RgbaImage::new(30, 20));
    let clip = Clip::raw(vec![good.clone(), good.clone()], 15);
    for format in [Format::Gif, Format::WebP, Format::Apng] {
        let mut sink = Short(0);
        let err = clip.write(&mut sink, format).unwrap_err();
        assert_eq!(sink.0, 1);
        assert_eq!(
            err.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::WriteZero
        );
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join(format!("existing.{}", format.ext()));
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), b"kept").unwrap();
        assert!(clip.export(&target, format).is_err());
        assert_eq!(fs::read(target.join("keep")).unwrap(), b"kept");
        let file = dir.path().join("invalid");
        let empty = Arc::new(RgbaImage::new(0, 0));
        for frames in [
            vec![],
            vec![empty.clone()],
            vec![good.clone(), empty],
            vec![good.clone(), Arc::new(RgbaImage::new(30, 21))],
        ] {
            let invalid = Clip::raw(frames, 10);
            assert!(invalid.export(&file, format).is_err());
            if invalid.is_empty() && format != Format::Gif {
                assert!(invalid.encode(format).unwrap().is_empty());
            } else {
                assert!(invalid.encode(format).is_err());
            }
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
    assert!(
        Clip::raw(vec![Arc::new(RgbaImage::new(65536, 1))], 10)
            .encode(Format::Gif)
            .is_err()
    );
}
