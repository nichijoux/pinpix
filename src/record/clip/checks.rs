use super::*;
use image::Rgba;
use tempfile::tempdir;
fn sample(w: u32, h: u32, seed: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([(x + seed) as u8, (y * 3) as u8, (y * x + seed) as u8, 255])
    })
}
#[test]
fn spill_seek_and_independent_trims() {
    let dir = tempdir().unwrap();
    let mut cache = Cache::new(dir.path().to_owned(), (80, 55), 10);
    let first = sample(80, 55, 0);
    cache.push(&first).unwrap();
    let bytes = cache.memory();
    cache.push(&first).unwrap();
    assert_eq!(cache.memory(), bytes);
    assert!(cache.clip.repeated(1));
    cache.budget = 0;
    for i in 2..6 {
        cache.push(&sample(80, 55, i)).unwrap()
    }
    let mut clip = cache.finish();
    assert_eq!(clip.len(), 6);
    assert_eq!(clip.duration(), Duration::from_millis(600));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    for i in [5, 0, 3, 2, 1, 4] {
        assert_eq!(
            clip.frame(i).unwrap(),
            sample(80, 55, if i == 1 { 0 } else { i as u32 })
        );
    }
    assert!(clip.frame(6).is_err());
    let ram = clip.trim(-1, 1);
    assert_eq!(ram.len(), 2);
    assert!(ram.blocks.iter().all(|b| matches!(b, Block::Packed(_))));
    let a = clip.trim(2, 4);
    let b = clip.trim(99, 100);
    clip.close();
    clip.close();
    assert!(clip.is_empty() && clip.frame(0).is_err());
    std::thread::scope(|scope| {
        for (j, part) in [a, b].into_iter().enumerate() {
            scope.spawn(move || {
                for _ in 0..30 {
                    for i in 0..part.len() {
                        assert_eq!(
                            part.frame(i).unwrap(),
                            sample(80, 55, (2 + 3 * j + i) as u32)
                        )
                    }
                }
            });
        }
    });
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    assert_eq!(ram.frame(1).unwrap(), first);
}
#[test]
fn raw_trim_selects_only_the_requested_frame() {
    let first = Arc::new(sample(20, 20, 0));
    let weak = Arc::downgrade(&first);
    let mut clip = Clip::raw(
        vec![
            first,
            Arc::new(sample(20, 20, 1)),
            Arc::new(sample(20, 20, 2)),
        ],
        15,
    );
    let only = clip.trim(1, 1);
    clip.close();
    assert!(weak.upgrade().is_none());
    assert_eq!(only.len(), 1);
    assert_eq!(only.frame(0).unwrap(), sample(20, 20, 1));
}
#[test]
fn production_budget_and_noisy_1080p() {
    assert_eq!(CACHE_BYTES, 32 << 20);
    assert_eq!(DISK_RESERVE, 512 << 20);
    let dir = tempdir().unwrap();
    let mut cache = Cache::new(dir.path().to_owned(), (1920, 1080), 15);
    let mut seed = 1u32;
    let mut img = RgbaImage::from_fn(1920, 1080, |_, _| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let [a, b, c, _] = seed.to_le_bytes();
        Rgba([a, b, c, 255])
    });
    for i in 0..5 {
        img.as_mut()[0] = i;
        cache.push(&img).unwrap();
        assert!(cache.memory() <= CACHE_BYTES);
        assert_eq!(
            matches!(cache.clip.blocks[i as usize], Block::Packed(_)),
            i < 4
        );
    }
    let bytes = cache.disk();
    assert!(bytes > 0);
    cache.push(&img).unwrap();
    assert_eq!(cache.disk(), bytes);
    let clip = cache.finish();
    assert_eq!(clip.len(), 6);
    assert_eq!(clip.duration(), Duration::from_millis(400));
    assert!(clip.repeated(5));
    for i in [5, 0, 4, 3, 1, 2] {
        img.as_mut()[0] = i.min(4) as u8;
        let got = clip.frame(i).unwrap();
        assert!(got == img, "corrupt frame {i}");
    }
    drop(clip);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
#[test]
fn blocked_directory_low_space_and_corruption() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("blocked");
    fs::write(&file, b"keep").unwrap();
    for (path, disk_full) in [(file.clone(), false), (dir.path().to_owned(), true)] {
        let mut cache = Cache::new(path, (40, 22), 12);
        cache.push(&sample(40, 22, 1)).unwrap();
        cache.budget = 0;
        if disk_full {
            cache.space = |_| Ok(DISK_RESERVE)
        }
        let error = cache.push(&sample(40, 22, 2)).unwrap_err();
        if disk_full {
            assert!(error.to_string().contains("insufficient"))
        }
        let clip = cache.finish();
        assert_eq!(clip.len(), 1);
        assert_eq!(clip.frame(0).unwrap(), sample(40, 22, 1));
        assert_eq!(fs::read(&file).unwrap(), b"keep");
    }
    let mut cache = Cache::new(dir.path().to_owned(), (40, 22), 12);
    cache.budget = 0;
    cache.push(&sample(40, 22, 2)).unwrap();
    cache.file.as_ref().unwrap().file.set_len(0).unwrap();
    assert!(cache.finish().frame(0).is_err());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
#[test]
fn sparse_spill_preserves_offsets_crc_and_trim_ownership() {
    let dir = tempdir().unwrap();
    let mut state = 789u32;
    let reference = RgbaImage::from_fn(517, 137, |_, _| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        Rgba(state.to_le_bytes())
    });
    let len = reference.len();
    let mut cache = Cache::new(dir.path().into(), reference.dimensions(), 15);
    cache.budget = len;
    cache.push(&reference).unwrap();
    assert_eq!(cache.memory(), len);
    let mut frames = Vec::new();
    for offsets in [
        &[0usize][..],
        &[256],
        &[567, 1089, len - 1],
        &[len - 1],
        &[len - 1],
        &[],
    ] {
        let mut frame = reference.clone();
        for &i in offsets {
            frame.as_mut()[i] ^= 0xab;
        }
        cache.push(&frame).unwrap();
        frames.push(frame);
    }
    assert!((1..=2048).contains(&cache.disk()));
    let mut clip = cache.finish();
    let part = clip.trim(1, 6);
    clip.close();
    for i in [4, 0, 1, 2, 5, 3] {
        assert_eq!(part.repeated(i), i == 4);
        assert_eq!(part.frame(i).unwrap(), frames[i]);
    }
    let Block::Disk(disk) = &part.blocks[2] else {
        panic!()
    };
    // Corrupt the offset while leaving the actual pixels intact.
    let mut id = [0u8; 4];
    read_at(&disk.file, disk.at, &mut id).unwrap();
    id[0] ^= 1;
    append(&disk.file, disk.at, &id).unwrap();
    assert!(part.frame(2).is_err());
    assert_eq!(part.frame(3).unwrap(), frames[3]);
    drop(part);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn stationary_compressed_frames_resume_after_a_change() {
    let dir = tempdir().unwrap();
    let mut frame = RgbaImage::from_pixel(768, 256, Rgba([124, 38, 16, 255]));
    let mut cache = Cache::new(dir.path().into(), frame.dimensions(), 20);
    for i in [7, 7, 7, 0, 0, 1, 1, 1] {
        frame.put_pixel(651, 220, Rgba([i; 4]));
        cache.push(&frame).unwrap();
    }
    let clip = cache.finish();
    for (n, i) in [7, 7, 7, 0, 0, 1, 1, 1].into_iter().enumerate() {
        assert_eq!(clip.repeated(n), !matches!(n, 0 | 3 | 5));
        frame.put_pixel(651, 220, Rgba([i; 4]));
        assert_eq!(clip.frame(n).unwrap(), frame);
    }
}

#[test]
fn full_index_is_shared_and_raw_disk_reads_still_verify_the_crc() {
    let dir = tempdir().unwrap();
    let mut cache = Cache::new(dir.path().into(), (1, 1), 15);
    cache.budget = 0;
    let pixel = sample(1, 1, 42);
    cache.push(&pixel).unwrap();
    cache.push(&pixel).unwrap();
    let mut original = cache.finish();
    let full = original.trim(-1, 100);
    assert!(Arc::ptr_eq(&full.blocks, &original.blocks));
    original.close();
    let mut reader = Reader::default();
    let mut dest = RgbaImage::new(0, 0);
    reader.read(&full, 1, &mut dest).unwrap();
    assert_eq!(dest, pixel);
    assert!(reader.bytes.is_empty());
    let Block::Disk(disk) = &full.blocks[0] else {
        panic!()
    };
    append(&disk.file, disk.at, &[0; 4]).unwrap();
    assert!(
        reader
            .read(&full, 0, &mut dest)
            .unwrap_err()
            .to_string()
            .contains("corrupt")
    );
}

#[test]
fn raw_frames_use_only_the_visible_pixels() {
    let img = RgbaImage::from_raw(1, 1, vec![10, 20, 30, 255, 0, 1, 2, 3]).unwrap();
    let clip = Clip::raw(vec![Arc::new(img.clone())], 12);
    let mut dest = img;
    Reader::default().read(&clip, 0, &mut dest).unwrap();
    assert_eq!(dest.as_raw(), &[10, 20, 30, 255]);
    assert_eq!(clip.frame(0).unwrap(), dest);
}

#[test]
fn nested_trim_and_recycled_buffer() {
    let dir = tempdir().unwrap();
    let mut cache = Cache::new(dir.path().to_owned(), (64, 35), 10);
    cache.budget = 0;
    for i in [1, 2, 2, 3] {
        cache.push(&sample(64, 35, i)).unwrap()
    }
    let mut clip = cache.finish();
    let mut preview = clip.trim(0, 99);
    let export = clip.trim(2, 3);
    let one = preview.trim(3, -1);
    clip.close();
    clip.close();
    assert_eq!(one.len(), 1);
    assert_eq!(export.duration(), Duration::from_millis(200));
    assert!(!export.repeated(0));
    assert!(preview.repeated(2));
    let mut first = preview.frame(3).unwrap();
    let mut spare = RgbaImage::new(65, 35);
    let mut reader = Reader::default();
    assert!(reader.read(&preview, usize::MAX, &mut spare).is_err());
    reader.read(&preview, 1, &mut spare).unwrap();
    assert_eq!(spare, sample(64, 35, 2));
    assert_eq!(first, sample(64, 35, 3));
    let saved = first.as_ptr();
    reader.read(&preview, 0, &mut first).unwrap();
    assert_eq!(first.as_ptr(), saved);
    assert_eq!(first, sample(64, 35, 1));
    preview.close();
    assert!(reader.read(&preview, 0, &mut first).is_err());
    assert_eq!(one.frame(0).unwrap(), sample(64, 35, 3));
    drop(one);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    assert_eq!(export.frame(0).unwrap(), sample(64, 35, 2));
    drop(export);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}
