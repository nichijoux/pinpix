//! Keep network I/O and its timer on the calling worker, independent of the
//! GPUI event loop. Cancelling also drops a pending connect or body read.
use crate::{storage, task::Cancel};
use anyhow::{Result, ensure};
use reqwest::{Client, Response};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::{Duration, Instant},
};

pub const TRANSFER_BUFFER: usize = 128 << 10;

/// Read at most the requested prefix. Callers rejecting oversized responses
/// request one extra byte, while error messages can use the prefix as-is.
pub(crate) async fn prefix(mut response: Response, max: usize, cancel: &Cancel) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while bytes.len() < max {
        cancel.check()?;
        let Some(chunk) = response
            .chunk()
            .await
            .map_err(reqwest::Error::without_url)?
        else {
            break;
        };
        bytes.extend_from_slice(&chunk[..chunk.len().min(max - bytes.len())]);
    }
    Ok(bytes)
}

/// Both update packages and OCR models can survive a previous attempt.
/// File size alone cannot distinguish a reusable copy from damaged data.
pub fn verified_file(path: &Path, size: Option<u64>, expected: &str, cancel: &Cancel) -> bool {
    if !fs::symlink_metadata(path)
        .is_ok_and(|m| storage::regular(&m) && size.is_none_or(|s| s == m.len()))
    {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut hash = Sha256::new();
    let mut buffer = vec![0; TRANSFER_BUFFER];
    while !cancel.stopped() {
        match file.read(&mut buffer) {
            Ok(0) => return format!("{:x}", hash.finalize()).eq_ignore_ascii_case(expected),
            Ok(n) => hash.update(&buffer[..n]),
            Err(_) => return false,
        }
    }
    false
}

/// Report the first partial chunk immediately, even if the connection
/// then stalls. Completion belongs to the caller after validation.
pub async fn download_into(
    mut response: Response,
    out: &mut impl Write,
    total: u64,
    cancel: &Cancel,
    mut progress: impl FnMut(u64),
) -> Result<(u64, String)> {
    let mut hash = Sha256::new();
    let mut received = 0;
    let mut last = None;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        cancel.check()?;
        received += chunk.len() as u64;
        ensure!(total == 0 || received <= total, "下载文件超出预期大小");
        hash.update(&chunk);
        out.write_all(&chunk)?;
        if received != total
            && last.is_none_or(|at: Instant| at.elapsed() >= Duration::from_millis(80))
        {
            progress(received);
            cancel.check()?;
            last = Some(Instant::now());
        }
    }
    cancel.check()?;
    Ok((received, format!("{:x}", hash.finalize())))
}

pub fn run<T>(cancel: &Cancel, work: impl Future<Output = Result<T>>) -> Result<T> {
    cancel.check()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(cancel.interruptible(work))
}
pub fn client(timeout_secs: u64) -> Result<Client> {
    Ok(client_builder(timeout_secs).build()?)
}
pub fn client_builder(timeout_secs: u64) -> reqwest::ClientBuilder {
    Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent("PinPix/1.0")
}

#[cfg(test)]
pub mod mock;
