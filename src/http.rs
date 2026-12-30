//! Keep network I/O and its timer on the calling worker, independent of the
//! GPUI event loop. Cancelling also drops a pending connect or body read.
use crate::task::Cancel;
use anyhow::Result;
use reqwest::Client;
use std::time::Duration;

pub fn run<T>(cancel: &Cancel, work: impl Future<Output = Result<T>>) -> Result<T> {
    cancel.check()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(futures_lite::future::or(work, async {
        loop {
            cancel.check()?;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }))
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
