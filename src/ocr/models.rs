//! PinPix 1.1.1 model assets. Only the explicitly named ONNX Runtime files
//! from the verified wheel become executable dependencies of the application.
use crate::{http, task::Cancel};
use anyhow::{Context, Result, ensure};
use reqwest::Client;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
    time::Duration,
};
use tempfile::NamedTempFile;

pub const DET: &str = "PP-OCRv6_det_small.onnx";
pub const REC: &str = "PP-OCRv6_rec_small.onnx";
pub const DLL: &str = "onnxruntime.dll";
const PROVIDER: &str = "onnxruntime_providers_shared.dll";
const FILES: [&str; 4] = [DET, REC, DLL, PROVIDER];

#[derive(Clone, Copy)]
struct Asset<'a> {
    name: &'a str,
    label: &'a str,
    url: &'a str,
    sha: &'a str,
}

#[cfg(target_arch = "x86_64")]
const RUNTIME: Asset = Asset {
    name: "onnxruntime-1.32.0-win_amd64.whl",
    label: "ONNX Runtime 推理引擎",
    url: "https://files.pythonhosted.org/packages/a9/3e/27039badc39a1b01628b6b40b1ff1bf4a886e6dfb2f311c483606b7c86f7/onnxruntime-1.32.0-cp312-cp312-win_amd64.whl",
    sha: "efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40",
};
#[cfg(target_arch = "aarch64")]
const RUNTIME: Asset = Asset {
    name: "onnxruntime-1.32.0-win_arm64.whl",
    label: "ONNX Runtime 推理引擎",
    url: "https://files.pythonhosted.org/packages/5d/e1/2ee4e15cebe7c2868e1d9ef391450db0951e6bbb2f01b2eb926722e19397/onnxruntime-1.32.0-cp312-cp312-win_arm64.whl",
    sha: "64d394c69d561af3efd4d4f49dcac8f11d0ce135a20701c16d53b74056cd4cf8",
};
const ASSETS: [Asset; 3] = [
    Asset {
        name: DET,
        label: "PP-OCRv6 文本检测模型",
        url: "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/det/PP-OCRv6_det_small.onnx",
        sha: "090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f",
    },
    Asset {
        name: REC,
        label: "PP-OCRv6 中文识别模型",
        url: "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/rec/PP-OCRv6_rec_small.onnx",
        sha: "6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884",
    },
    RUNTIME,
];

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub stage: String,
    pub percent: f64,
    pub index: usize,
    pub count: usize,
    pub downloaded: u64,
    pub total: u64,
}
fn size(dir: &Path, name: &str) -> u64 {
    if dir.as_os_str().is_empty() {
        return 0;
    }
    dir.join(name)
        .symlink_metadata()
        .ok()
        .filter(|m| m.is_file())
        .map_or(0, |m| m.len())
}
pub fn installed(dir: &Path) -> bool {
    FILES[..3].iter().all(|name| size(dir, name) >= 1024)
}
pub fn usage(dir: &Path) -> u64 {
    FILES.iter().map(|name| size(dir, name)).sum()
}

pub(super) fn remove(dir: &Path) -> io::Result<()> {
    if dir.as_os_str().is_empty() {
        return Ok(());
    }
    let mut first = None;
    for name in FILES {
        if let Err(e) = fs::remove_file(dir.join(name))
            && e.kind() != io::ErrorKind::NotFound
            && first.is_none()
        {
            first = Some(e)
        }
    }
    first.map_or(Ok(()), Err)
}

fn extract(wheel: &mut File, dir: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(wheel)?;
    let mut files = vec![];
    for name in [DLL, PROVIDER] {
        let key = format!("onnxruntime/capi/{name}");
        let mut src = match zip.by_name(&key) {
            Ok(f) => f,
            Err(zip::result::ZipError::FileNotFound) if name == PROVIDER => continue,
            Err(e) => return Err(e).context("安装包中未找到 onnxruntime.dll"),
        };
        let mut tmp = NamedTempFile::new_in(dir)?;
        io::copy(&mut src, tmp.as_file_mut())?;
        files.push((tmp, dir.join(name)));
    }
    for (tmp, path) in files.into_iter().rev() {
        tmp.persist(path)?;
    }
    Ok(())
}

pub fn install(dir: &Path, cancel: &Cancel, progress: impl FnMut(Progress)) -> Result<()> {
    install_assets(dir, cancel, &ASSETS, progress)
}

fn install_assets(
    dir: &Path,
    cancel: &Cancel,
    assets: &[Asset<'_>],
    mut progress: impl FnMut(Progress),
) -> Result<()> {
    ensure!(!dir.as_os_str().is_empty(), "未配置模型存储目录");
    fs::create_dir_all(dir).context("创建模型目录失败")?;
    http::run(cancel, async {
        let client = http::client(300)?;
        let count = assets.len();
        let mut shown = 0_f64;
        for (i, &asset) in assets.iter().enumerate() {
            cancel.check()?;
            let index = i + 1;
            let wheel = asset.name.ends_with(".whl");
            if !wheel && http::verified_file(&dir.join(asset.name), None, asset.sha, cancel) {
                progress(Progress {
                    stage: format!("{} 已就绪", asset.label),
                    percent: index as f64 * 100. / count as f64,
                    index,
                    count,
                    ..Default::default()
                });
                continue;
            }
            let mut tmp = download(&client, asset, dir, cancel, |downloaded, total| {
                let fraction = if total > 0 {
                    downloaded as f64 / total as f64
                } else {
                    0.
                };
                let percent = (i as f64 + fraction) * 100. / count as f64;
                shown = shown.max(if wheel {
                    percent.min(96.)
                } else {
                    percent.min(99.)
                });
                progress(Progress {
                    stage: format!("正在下载 {} ({index}/{count})", asset.label),
                    percent: shown,
                    index,
                    count,
                    downloaded,
                    total,
                })
            })
            .await?;
            cancel.check()?;
            if wheel {
                progress(Progress {
                    stage: "正在解压 ONNX Runtime 引擎...".into(),
                    percent: 96.,
                    index,
                    count,
                    ..Default::default()
                });
                cancel.check()?;
                extract(tmp.as_file_mut(), dir)?;
            } else {
                tmp.persist(dir.join(asset.name))?;
            }
        }
        progress(Progress {
            stage: "PP-OCRv6 离线引擎安装完成".into(),
            percent: 100.,
            index: count,
            count,
            ..Default::default()
        });
        Ok(())
    })
}

#[derive(Debug)]
struct Retry(anyhow::Error);
impl std::fmt::Display for Retry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:#}", self.0)
    }
}
impl std::error::Error for Retry {}
async fn download(
    client: &Client,
    asset: Asset<'_>,
    dir: &Path,
    cancel: &Cancel,
    mut progress: impl FnMut(u64, u64),
) -> Result<NamedTempFile> {
    for attempt in 0..3 {
        cancel.check()?;
        progress(0, 0);
        match fetch(client, asset, dir, cancel, &mut progress).await {
            Ok(file) => return Ok(file),
            Err(e) if !e.is::<Retry>() => return Err(e),
            Err(e) => {
                cancel.check()?;
                log::warn!("OCR asset {}: attempt {} failed", asset.name, attempt + 1);
                if attempt == 2 {
                    anyhow::bail!("{e}（自动重试 2 次后仍失败，请检查网络后重试）")
                }
                tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
            }
        }
    }
    unreachable!()
}
async fn fetch(
    client: &Client,
    asset: Asset<'_>,
    dir: &Path,
    cancel: &Cancel,
    progress: &mut impl FnMut(u64, u64),
) -> Result<NamedTempFile> {
    let req = client.get(asset.url).build()?;
    let res = tokio::time::timeout(Duration::from_secs(30), client.execute(req))
        .await
        .map_err(|_| Retry(anyhow::anyhow!("下载 {} 超时", asset.label)))?
        .map_err(|e| {
            Retry(
                anyhow::Error::from(e.without_url()).context(format!("下载 {} 失败", asset.label)),
            )
        })?;
    let status = res.status().as_u16();
    if status != 200 {
        let error = anyhow::anyhow!("下载 {} 返回状态 {status}", asset.label);
        return Err(if matches!(status, 408 | 429 | 500..=599) {
            Retry(error).into()
        } else {
            error
        });
    }
    let mut file = tempfile::Builder::new()
        .suffix(".download")
        .tempfile_in(dir)?;
    let total = res.content_length().unwrap_or(0);
    let (downloaded, digest) =
        http::download_into(res, &mut file, total, cancel, |n| progress(n, total))
            .await
            .map_err(|e| {
                if e.is::<reqwest::Error>() {
                    Retry(anyhow::anyhow!("读取 {} 失败（网络连接中断）", asset.label)).into()
                } else {
                    e
                }
            })?;
    file.flush()?;
    progress(downloaded, total);
    if !asset.sha.is_empty() && !digest.eq_ignore_ascii_case(asset.sha) {
        return Err(Retry(anyhow::anyhow!("{} 校验失败 (SHA256 不匹配)", asset.label)).into());
    }
    Ok(file)
}

#[cfg(test)]
mod checks;
