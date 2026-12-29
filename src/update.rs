//! GitHub latest-release checks for the fixed PinPix repository. The legacy
//! update_repo preference does not influence the network or install target.
use crate::{VERSION, http, storage, task::Cancel};
use anyhow::{Context, Result, ensure};
use reqwest::header::{ACCEPT, USER_AGENT};
use serde::Deserialize;
use std::{
    cmp::Ordering,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
pub const REPO: &str = "nichijoux/pinpix";
pub const ARCH: &str = if cfg!(target_arch = "aarch64") {
    "arm64"
} else {
    "amd64"
};
const API: &str = "https://api.github.com";
const BODY_LIMIT: usize = 2 << 20;

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    #[serde(rename = "browser_download_url")]
    pub url: String,
}
#[derive(Debug, Default, Clone)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub title: String,
    pub notes: String,
    pub html_url: String,
    pub published: Option<chrono::DateTime<chrono::FixedOffset>>,
    pub asset: Asset,
}

#[derive(Debug, Clone)]
pub struct Check {
    pub current: String,
    pub newer: bool,
    pub release: Option<Release>,
    pub checked_at: SystemTime,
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
fn select(assets: Vec<Asset>, arch: &str) -> Asset {
    let mut best = Asset::default();
    let mut priority = -1;
    for a in assets {
        let name = a.name.to_ascii_lowercase();
        if !name.ends_with(".exe") {
            continue;
        }
        let score = if name.contains("setup") && name.contains(arch) {
            100
        } else if name.contains("portable") && name.contains(arch) {
            80
        } else if arch == "amd64" && name == "pinpix.exe" {
            70
        } else if name.contains("setup") {
            50
        } else {
            0
        };
        // Strict comparison preserves first match and the original fallback
        // to an unqualified or foreign installer if no native asset exists.
        if score > priority {
            priority = score;
            best = a;
        }
    }
    best
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Metadata {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<Asset>,
}
fn result(data: &[u8], version: &str, arch: &str) -> Result<Check> {
    let gh: Metadata = serde_json::from_slice(data).context("解析更新信息失败")?;
    let time = gh
        .published_at
        .as_deref()
        .map(chrono::DateTime::parse_from_rfc3339)
        .transpose()
        .context("解析更新信息失败")?;
    let latest = normalized(&gh.tag_name).to_owned();
    let current = normalized(version).to_owned();
    let newer = !latest.is_empty() && compare(&latest, &current).is_gt();
    let release = (!latest.is_empty()).then(|| Release {
        version: latest,
        tag: gh.tag_name,
        title: gh.name.unwrap_or_default(),
        notes: gh.body.unwrap_or_default().trim().into(),
        html_url: gh.html_url,
        published: time,
        asset: select(gh.assets, arch),
    });
    Ok(Check {
        current,
        newer,
        release,
        checked_at: SystemTime::now(),
    })
}
pub fn latest(cancel: &Cancel) -> Result<Check> {
    fetch(API, REPO, VERSION, ARCH, cancel)
}
fn fetch(base: &str, repo: &str, current: &str, arch: &str, cancel: &Cancel) -> Result<Check> {
    let repo = repo.trim().trim_matches('/');
    let repo = if repo.is_empty() { REPO } else { repo };
    ensure!(repo.contains('/'), "更新仓库配置无效");
    let endpoint = format!("{base}/repos/{repo}/releases/latest");
    http::run(cancel, async move {
        let mut response = http::client(15)?
            .get(endpoint)
            .header(ACCEPT, "application/vnd.github+json")
            .header(
                USER_AGENT,
                format!("PinPix-Updater/{}", normalized(current)),
            )
            .send()
            .await
            .map_err(|e| e.without_url())
            .context("检查更新网络失败")?;
        let status = response.status().as_u16();
        if status == 404 {
            return Ok(Check {
                current: current.into(),
                newer: false,
                release: None,
                checked_at: SystemTime::now(),
            });
        }
        ensure!(status < 300, "GitHub API 返回 HTTP {status}");
        let mut bytes = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
            cancel.check()?;
            ensure!(bytes.len() + chunk.len() <= BODY_LIMIT, "解析更新信息失败");
            bytes.extend_from_slice(&chunk);
        }
        result(&bytes, current, arch)
    })
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
    pub percent: f64,
    pub received: u64,
    pub total: u64,
}
fn filename(name: &str) -> Result<&str> {
    if name.is_empty() {
        return Ok("PinPix-update.exe");
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| {
                n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³")
            });
    ensure!(
        !name.contains(['/', '\\', ':', '\0']) && !name.ends_with([' ', '.']) && !device,
        "invalid update asset filename"
    );
    Ok(name)
}

pub fn download(
    asset: &Asset,
    dir: &Path,
    cancel: &Cancel,
    mut progress: impl FnMut(Progress),
) -> Result<PathBuf> {
    ensure!(
        !asset.url.trim().is_empty(),
        "当前发行版未提供可下载的 Windows 安装包"
    );
    let name = filename(&asset.name)?;
    cancel.check()?;
    fs::create_dir_all(dir)?;
    storage::cleanup_updates(dir, SystemTime::now());
    let target = dir.join(name);
    http::run(cancel, async move {
        let mut response = http::client(600)?
            .get(&asset.url)
            .header(USER_AGENT, "PinPix-Updater")
            .send()
            .await
            .map_err(|e| e.without_url())?;
        let code = response.status().as_u16();
        ensure!(code == 200, "下载更新失败 (HTTP {code})");
        let total = response
            .content_length()
            .filter(|n| *n > 0)
            .unwrap_or(asset.size);
        // A unique sibling avoids following a stale partial file or link.
        let mut part = tempfile::Builder::new()
            .prefix("PinPix-")
            .suffix(".part")
            .tempfile_in(dir)?;
        let mut received = 0;
        let mut last = Instant::now();
        while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
            cancel.check()?;
            part.write_all(&chunk)?;
            received += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(80) {
                let percent = if total == 0 {
                    0.
                } else {
                    received as f64 * 100. / total as f64
                };
                progress(Progress {
                    percent,
                    received,
                    total,
                });
                cancel.check()?;
                last = Instant::now();
            }
        }
        part.as_file().sync_all()?;
        cancel.check()?;
        part.into_temp_path()
            .persist(&target)
            .map_err(|e| e.error)?;
        progress(Progress {
            percent: 100.,
            received,
            total,
        });
        Ok(target)
    })
}

#[cfg(test)]
mod checks;
