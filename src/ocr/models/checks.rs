use super::*;
use crate::http::mock::{Server, reply};
use sha2::{Digest, Sha256};
use std::time::Instant;
use tempfile::tempdir;

#[test]
fn repair_checks_existing_models_and_keeps_them_on_cancellation() {
    let dir = tempdir().unwrap();
    let body = "model".repeat(256);
    let sha = format!("{:x}", Sha256::digest(&body));
    let server = Server::new(move |_, _| reply(200, &body));
    let url = server.url();
    let model = Asset {
        name: DET,
        label: "test",
        url: &url,
        sha: &sha,
    };
    let path = dir.path().join(DET);
    let data = "model".repeat(256);
    fs::write(&path, &data).unwrap();
    install_assets(dir.path(), &Cancel::default(), &[model], |_| {}).unwrap();
    assert!(server.requests().is_empty());
    let damaged = "wrong".repeat(256);
    fs::write(&path, &damaged).unwrap();
    let stop = Cancel::default();
    let result = install_assets(dir.path(), &stop, &[model], |p| {
        if p.downloaded > 0 {
            stop.cancel();
        }
    });
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert_eq!(fs::read_to_string(&path).unwrap(), damaged);
    let mut last = 0.;
    install_assets(dir.path(), &Cancel::default(), &[model], |p| {
        assert!((last..=100.).contains(&p.percent));
        last = p.percent;
    })
    .unwrap();
    assert_eq!(last, 100.);
    assert_eq!(server.requests().len(), 2);
    assert_eq!(fs::read_to_string(path).unwrap(), data);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

fn probe(
    cancel: Cancel,
    worker: impl Fn(usize) -> Vec<u8> + Send + 'static,
) -> (usize, Result<Vec<u8>>) {
    let dir = tempdir().unwrap();
    let url = Server::new(move |i, r| {
        assert!(r.head.starts_with("GET / HTTP/1.1"));
        assert!(
            r.head
                .to_ascii_lowercase()
                .contains("user-agent: pinpix/1.0")
        );
        assert!(r.body.is_empty());
        worker(i)
    });
    let addr = url.url();
    let sha = format!("{:x}", Sha256::digest(b"runtime"));
    let asset = Asset {
        name: "runtime",
        label: "runtime",
        url: &addr,
        sha: &sha,
    };
    let out = http::run(&cancel, async {
        let client = http::client(5)?;
        let f = download(&client, asset, dir.path(), &cancel, |_, _| {}).await?;
        Ok(fs::read(f.path())?)
    });
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    (url.requests().len(), out)
}
fn short() -> Vec<u8> {
    b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\nincomplete".to_vec()
}
#[test]
fn download_retryable_errors() {
    let mut checks = vec![];
    for bad in [
        short(),
        reply(408, ""),
        reply(429, ""),
        reply(502, ""),
        reply(503, ""),
        reply(200, "corrupted"),
    ] {
        checks.push(std::thread::spawn(move || {
            let (attempts, result) = probe(Cancel::default(), move |i| {
                if i == 0 {
                    bad.clone()
                } else {
                    reply(200, "runtime")
                }
            });
            assert_eq!(attempts, 2);
            assert_eq!(result.unwrap(), b"runtime");
        }))
    }
    for check in checks {
        check.join().unwrap()
    }
}
#[test]
fn download_exhaustion() {
    let (attempts, result) = probe(Cancel::default(), |_| short());
    assert_eq!(attempts, 3);
    assert!(result.unwrap_err().to_string().contains("网络连接中断"));
}
#[test]
fn permanent_status_and_cancelled_retry() {
    let (attempts, result) = probe(Cancel::default(), |_| reply(404, "missing"));
    assert_eq!(attempts, 1);
    assert!(result.unwrap_err().to_string().contains("404"));
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let now = Instant::now();
    let (attempts, result) = probe(cancel, move |_| {
        stop.cancel();
        reply(503, "busy")
    });
    assert_eq!(attempts, 1);
    assert_eq!(result.unwrap_err().to_string(), "cancelled");
    assert!(now.elapsed() < Duration::from_millis(500));
    let cancel = Cancel::default();
    cancel.cancel();
    let (attempts, result) = probe(cancel, |_| unreachable!());
    assert!(result.is_err());
    assert_eq!(attempts, 0);
}

fn wheel(names: &[&str]) -> File {
    let mut zip = zip::ZipWriter::new(tempfile::tempfile().unwrap());
    for name in names {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&[1u8; 1024]).unwrap()
    }
    zip.finish().unwrap()
}
#[test]
fn install_files_and_repeat_removal() {
    let dir = tempdir().unwrap();
    let path = &dir.path().join("ocr");
    fs::create_dir(path).unwrap();
    let main = "onnxruntime/capi/onnxruntime.dll";
    assert!(extract(&mut wheel(&["foreign/onnxruntime.dll"]), path).is_err());
    extract(
        &mut wheel(&[main, "../ignore.dll", "onnxruntime/capi/extra.dll"]),
        path,
    )
    .unwrap();
    assert!(!dir.path().join("ignore.dll").exists());
    assert_eq!(fs::read_dir(path).unwrap().count(), 1);
    assert_eq!(size(path, DLL), 1024);
    fs::write(path.join(DET), [0u8; 1024]).unwrap();
    fs::write(path.join(REC), [0u8; 1023]).unwrap();
    assert!(!installed(path));
    fs::write(path.join(REC), [0u8; 1024]).unwrap();
    assert!(installed(path));
    assert_eq!(usage(path), 3072);
    extract(
        &mut wheel(&[main, "onnxruntime/capi/onnxruntime_providers_shared.dll"]),
        path,
    )
    .unwrap();
    fs::write(path.join("keep.txt"), [1; 15]).unwrap();
    assert_eq!(usage(path), 4096);
    for _ in 0..2 {
        remove(path).unwrap();
        assert!(!installed(path));
        assert_eq!(usage(path), 0);
    }
    assert_eq!(fs::read(path.join("keep.txt")).unwrap(), [1; 15]);
    assert!(install(Path::new(""), &Cancel::default(), |_| {}).is_err());
}
