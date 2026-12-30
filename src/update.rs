//! GitHub latest-release checks for the fixed PinPix repository. The legacy
//! update_repo preference does not influence the network or install target.
pub mod apply;

use apply::current_mode;
pub use apply::{Action, InstallMode, launch_upgrade};

use crate::{VERSION, http, storage, task::Cancel};
use anyhow::{Context, Result, ensure};
use reqwest::{
    Client, Response,
    header::{ACCEPT, LOCATION, USER_AGENT},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    fs,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
pub const REPO: &str = "nichijoux/pinpix";
pub const ARCH: &str = if cfg!(target_arch = "aarch64") {
    "arm64"
} else {
    "amd64"
};
const WEB: &str = "https://github.com";
const API: &str = "https://api.github.com";
const BODY_LIMIT: usize = 2 << 20;
const CHECKSUM_LIMIT: usize = 64 << 10;
const TRANSFER_BUFFER: usize = 128 * 1024;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    #[serde(rename = "browser_download_url")]
    pub url: String,
}

#[derive(Debug, Default)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub html_url: String,
    pub published: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub asset: Asset,
    pub mode: InstallMode,
    pub checksum_url: String,
}

impl InstallMode {
    fn package_name(self, version: &str, arch: &str) -> String {
        match self {
            Self::Installer => format!("pinpix-setup-{version}-{arch}.exe"),
            Self::Portable => format!("PinPix-{version}-windows-{arch}-portable.exe"),
        }
    }

    // Only names produced by installer/package.ps1 can become executable paths.
    fn accepts(self, name: &str, version: &str, arch: &str) -> bool {
        !version.is_empty()
            && version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            && (name.eq_ignore_ascii_case(&self.package_name(version, arch))
                || (self == Self::Portable
                    && arch == "amd64"
                    && name.eq_ignore_ascii_case("PinPix.exe")))
    }
}

fn normalized(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('v').unwrap_or(s)
}
fn parts(s: &str) -> ([i64; 3], bool, &str) {
    let s = normalized(s);
    let (v, pre) = s.split_once('-').unwrap_or((s, ""));
    let mut numbers = [0; 3];
    for (d, item) in numbers.iter_mut().zip(v.split('.')) {
        *d = item.parse().unwrap_or_default();
    }
    (numbers, pre.is_empty(), pre)
}
/// Compare the first three fields, then compare nonempty suffixes lexically.
pub fn compare(a: &str, b: &str) -> Ordering {
    parts(a).cmp(&parts(b))
}

// Keep the legacy fallback for release information. An incompatible fallback
// is never downloaded, even when it is the only .exe in the release.
fn select_for(assets: Vec<Asset>, version: &str, arch: &str, mode: InstallMode) -> (Asset, String) {
    let expected = mode.package_name(version, arch);
    let mut best = Asset::default();
    let mut priority = 0;
    let mut checksum_url = String::new();
    for asset in assets {
        if asset.name.eq_ignore_ascii_case("SHA256SUMS.txt") && checksum_url.is_empty() {
            checksum_url = asset.url;
            continue;
        }
        let name = asset.name.to_ascii_lowercase();
        if !name.ends_with(".exe") {
            continue;
        }
        let native = name.contains(arch);
        let setup = name.contains("setup");
        let score = if name.eq_ignore_ascii_case(&expected) {
            7
        } else if native && setup && mode == InstallMode::Installer {
            6
        } else if native && name.contains("portable") {
            5
        } else if arch == "amd64" && name == "pinpix.exe" {
            4
        } else if native && setup {
            3
        } else if setup {
            2
        } else {
            1
        };
        if score > priority {
            priority = score;
            best = asset;
        }
    }
    (best, checksum_url)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Metadata {
    tag_name: String,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<Asset>,
}

impl Metadata {
    fn newer(self, current: &str, arch: &str, mode: InstallMode) -> Result<Option<Release>> {
        let version = normalized(&self.tag_name);
        if version.is_empty() || !compare(version, current).is_gt() {
            return Ok(None);
        }
        let published = self
            .published_at
            .as_deref()
            .map(chrono::DateTime::parse_from_rfc3339)
            .transpose()
            .context("解析更新信息失败")?;
        let (asset, checksum_url) = select_for(self.assets, version, arch, mode);
        Ok(Some(Release {
            version: version.into(),
            notes: self.body.unwrap_or_default().trim().into(),
            html_url: self.html_url,
            published,
            asset,
            mode,
            checksum_url,
        }))
    }
}

async fn read_limited(mut response: Response, limit: usize, cancel: &Cancel) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
        cancel.check()?;
        ensure!(body.len() + chunk.len() <= limit, "响应超出大小限制");
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub fn latest(cancel: &Cancel) -> Result<Option<Release>> {
    fetch(WEB, API, VERSION, ARCH, current_mode(), cancel)
}

fn fetch(
    web: &str,
    api: &str,
    current: &str,
    arch: &str,
    mode: InstallMode,
    cancel: &Cancel,
) -> Result<Option<Release>> {
    http::run(cancel, async {
        let client = http::client_builder(15)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(format!("PinPix-Updater/{}", normalized(current)))
            .build()?;
        let api = format!("{api}/repos/{REPO}/releases");
        let tag = latest_tag(&client, web).await;
        cancel.check()?;
        let Some(tag) = tag else {
            return metadata(&client, format!("{api}/latest"), cancel)
                .await?
                .newer(current, arch, mode);
        };
        let version = normalized(&tag);
        if !compare(version, current).is_gt() {
            return Ok(None);
        }

        // The API adds notes, date and size. The release workflow fixes the file names.
        let info = metadata(&client, format!("{api}/tags/{tag}"), cancel).await;
        cancel.check()?;
        if let Ok(info) = info
            && info.tag_name == tag
        {
            return info.newer(current, arch, mode);
        }
        let base = format!("{web}/{REPO}/releases/download/{tag}");
        let name = mode.package_name(version, arch);
        Ok(Some(Release {
            version: version.into(),
            html_url: format!("{web}/{REPO}/releases/tag/{tag}"),
            asset: Asset {
                url: format!("{base}/{name}"),
                name,
                size: 0,
            },
            mode,
            checksum_url: format!("{base}/SHA256SUMS.txt"),
            ..Default::default()
        }))
    })
}

async fn latest_tag(client: &Client, web: &str) -> Option<String> {
    let response = client
        .head(format!("{web}/{REPO}/releases/latest"))
        .send()
        .await
        .ok()?;
    if !response.status().is_redirection() {
        return None;
    }
    let location = response.headers().get(LOCATION)?.to_str().ok()?;
    let url = response.url().join(location).ok()?;
    if url.origin() != response.url().origin() {
        return None;
    }
    let tag = url.path().strip_prefix(&format!("/{REPO}/releases/tag/"))?;
    let valid = regex::Regex::new(r"^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$").unwrap();
    valid.is_match(tag).then(|| tag.to_owned())
}

async fn metadata(client: &Client, url: String, cancel: &Cancel) -> Result<Metadata> {
    let response = client
        .get(url)
        .header(ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.without_url())
        .context("检查更新网络失败")?;
    let status = response.status().as_u16();
    if status == 404 {
        return Ok(Metadata::default());
    }
    ensure!(status == 200, "GitHub API 返回 HTTP {status}");
    let data = read_limited(response, BODY_LIMIT, cancel)
        .await
        .context("解析更新信息失败")?;
    serde_json::from_slice(&data).context("解析更新信息失败")
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub percent: f64,
    pub received: u64,
    pub total: u64,
    pub speed_bps: u64,
}

fn parse_sha256sums(text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim();
    if target.is_empty() {
        return None;
    }
    let mut found: Option<String> = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((hash, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let file = rest.trim_start();
        if !file
            .strip_prefix('*')
            .unwrap_or(file)
            .eq_ignore_ascii_case(target)
        {
            continue;
        }
        if hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
            || found
                .as_ref()
                .is_some_and(|prev| !prev.eq_ignore_ascii_case(hash))
        {
            return None;
        }
        found = Some(hash.to_ascii_lowercase());
    }
    found
}

impl Release {
    pub fn download(
        &self,
        dir: &Path,
        cancel: &Cancel,
        progress: impl FnMut(Progress),
    ) -> Result<PathBuf> {
        cancel.check()?;
        let asset = &self.asset;
        ensure!(
            self.mode == current_mode()
                && self.mode.accepts(&asset.name, &self.version, ARCH)
                && !asset.url.trim().is_empty(),
            "没有适合当前架构和安装方式的更新包，请前往发布页查看"
        );
        let sums = self.checksum_url.trim();
        ensure!(
            !sums.is_empty(),
            "当前发行版缺少 SHA256SUMS.txt，已停止更新"
        );
        fs::create_dir_all(dir)?;
        storage::cleanup_updates(dir, SystemTime::now());
        http::run(cancel, async {
            let client = http::client(600)?;
            let manifest = client
                .get(sums)
                .timeout(Duration::from_secs(30))
                .header(USER_AGENT, "PinPix-Updater")
                .send()
                .await
                .map_err(|e| e.without_url())
                .context("下载 SHA256SUMS.txt 失败")?;
            let code = manifest.status().as_u16();
            ensure!(code == 200, "获取校验清单失败 (HTTP {code})");
            let bytes = read_limited(manifest, CHECKSUM_LIMIT, cancel)
                .await
                .context("读取 SHA256SUMS.txt 失败")?;
            let text = std::str::from_utf8(&bytes).context("SHA256SUMS.txt 编码无效")?;
            let expected = parse_sha256sums(text, &asset.name)
                .with_context(|| format!("SHA256SUMS.txt 中缺少 {} 的有效校验值", asset.name))?;
            asset.save(&client, dir, &expected, cancel, progress).await
        })
    }
}

impl Asset {
    async fn save(
        &self,
        client: &reqwest::Client,
        dir: &Path,
        expected: &str,
        cancel: &Cancel,
        mut progress: impl FnMut(Progress),
    ) -> Result<PathBuf> {
        let target = dir.join(&self.name);
        if matches_cache(&target, self.size, expected, cancel) {
            cancel.check()?;
            progress(Progress {
                percent: 100.,
                received: self.size,
                total: self.size,
                speed_bps: 0,
            });
            return Ok(target);
        }

        cancel.check()?;
        let mut response = client
            .get(&self.url)
            .header(USER_AGENT, "PinPix-Updater")
            .send()
            .await
            .map_err(|e| e.without_url())?;
        let code = response.status().as_u16();
        ensure!(code == 200, "下载更新失败 (HTTP {code})");
        let total = response.content_length().unwrap_or(self.size);
        ensure!(
            self.size == 0 || total == self.size,
            "更新包大小与发布信息不符"
        );

        let part = tempfile::Builder::new()
            .prefix("PinPix-")
            .suffix(".part")
            .tempfile_in(dir)?;
        let mut writer = BufWriter::with_capacity(TRANSFER_BUFFER, part);
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        let started = Instant::now();
        let mut last = started;
        let speed = |bytes: u64| (bytes as f64 / started.elapsed().as_secs_f64().max(0.05)) as u64;
        while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
            cancel.check()?;
            received += chunk.len() as u64;
            ensure!(total == 0 || received <= total, "更新包超出预期大小");
            hasher.update(&chunk);
            writer.write_all(&chunk)?;
            if last.elapsed() >= Duration::from_millis(80) {
                let percent = if total == 0 {
                    0.
                } else {
                    (received as f64 * 100. / total as f64).min(99.)
                };
                progress(Progress {
                    percent,
                    received,
                    total,
                    speed_bps: speed(received),
                });
                cancel.check()?;
                last = Instant::now();
            }
        }
        cancel.check()?;
        ensure!(
            received > 0 && (total == 0 || received == total),
            "更新包不完整"
        );
        ensure!(
            format!("{:x}", hasher.finalize()) == expected,
            "更新包 SHA-256 校验失败，文件可能已损坏"
        );
        let part = writer.into_inner().map_err(|e| e.into_error())?;
        part.as_file().sync_all()?;
        cancel.check()?;
        part.into_temp_path()
            .persist(&target)
            .map_err(|e| e.error)?;
        progress(Progress {
            percent: 100.,
            received,
            total,
            speed_bps: speed(received),
        });
        Ok(target)
    }
}

// A failed launcher can leave a complete package. Always revalidate it
// against this request's manifest, even if the name and length are unchanged.
fn matches_cache(path: &Path, size: u64, expected: &str, cancel: &Cancel) -> bool {
    if size == 0
        || !fs::symlink_metadata(path).is_ok_and(|m| storage::regular(&m) && m.len() == size)
    {
        return false;
    }
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; TRANSFER_BUFFER];
    while !cancel.stopped() {
        match file.read(&mut buffer) {
            Ok(0) => return format!("{:x}", hasher.finalize()) == expected,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(_) => return false,
        }
    }
    false
}

#[cfg(test)]
mod checks;
