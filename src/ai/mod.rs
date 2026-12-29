//! OpenAI-compatible endpoints are contacted only by explicit UI requests.
//! Settings, URLs and response bodies stay out of application logs.
mod models;
use crate::{export, http, settings::Provider, task::Cancel};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::RgbaImage;
pub use models::{Catalog, List, Request};
use reqwest::{RequestBuilder, Response, Url};
use serde::Deserialize;
use serde_json::json;

pub const LANGUAGES: [&str; 17] = [
    "简体中文",
    "繁体中文",
    "English",
    "日本語",
    "한국어",
    "Français",
    "Deutsch",
    "Español",
    "Русский",
    "Português",
    "Italiano",
    "Nederlands",
    "Polski",
    "Türkçe",
    "العربية",
    "ไทย",
    "Tiếng Việt",
];
const LIMIT: usize = 4 << 20;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Vision {
    Translate,
    Document,
    Table,
    Formula,
}
impl Vision {
    pub fn title(self) -> &'static str {
        match self {
            Self::Translate => "ai.win_translate",
            Self::Document => "ai.win_document",
            Self::Table => "ai.win_table",
            Self::Formula => "ai.win_formula",
        }
    }
    pub fn prompt(self, target: &str) -> String {
        match self{
            Self::Translate=>{
                let target=if target.is_empty(){LANGUAGES[0]}else{target};
                format!("请准确识别图片中的全部文字，并翻译为地道自然的{target}。保持原有的段落换行与条目结构，仅输出译文内容，不要添加多余解释。")
            }
            Self::Document=>"请完整识别图片中的文档内容，精准还原标题层级（使用 Markdown #/##/###）、段落、列表与表格结构。仅输出整理后的 Markdown 文档内容，不要包裹在多余说明中。".into(),
            Self::Table=>"请精准识别图片中的表格数据，完整还原所有行与列。严格输出标准 Markdown 表格（使用 | 列1 | 列2 | 格式），不要添加任何前后解释文字。".into(),
            Self::Formula=>r"请精准识别图片中的数学/物理公式，并直接输出标准 LaTeX 公式代码（如 \int_{0}^{\tau} v_x(t)\,dt）。仅输出纯净 LaTeX 代码，不要包含 $$ 定界符或多余解释。".into(),
        }
    }
}

fn endpoint(base: &str, models: bool) -> Result<Url> {
    let mut url = Url::parse(base.trim().trim_end_matches('/')).context("invalid API Base URL")?;
    ensure!(
        matches!(url.scheme(), "http" | "https") && url.has_host(),
        "invalid API Base URL"
    );
    let path = url.path().trim_end_matches('/');
    let path = if models {
        path.strip_suffix("/chat/completions").unwrap_or(path)
    } else {
        path
    };
    let suffix = if models {
        "/models"
    } else {
        "/chat/completions"
    };
    let path = if path.ends_with(suffix) {
        path.to_string()
    } else {
        format!("{path}{suffix}")
    };
    url.set_path(&path);
    url.set_fragment(None);
    Ok(url)
}
fn authorize(req: RequestBuilder, cfg: &Provider) -> RequestBuilder {
    let key = cfg.api_key.trim();
    if key.is_empty() {
        req
    } else {
        req.bearer_auth(key)
    }
}
async fn limited(mut response: Response, max: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while bytes.len() < max {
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
#[derive(Deserialize)]
struct RemoteModel {
    #[serde(default)]
    id: String,
}
#[derive(Deserialize)]
struct ModelList {
    data: Option<Vec<RemoteModel>>,
}

pub fn list(cfg: &Provider, stop: &Cancel) -> Result<Vec<String>> {
    let url = endpoint(&cfg.base_url, true)?;
    http::run(stop, async {
        let request = http::client(20)?
            .get(url)
            .header("Accept", "application/json");
        let response = authorize(request, cfg)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .context("fetch models")?;
        let status = response.status();
        if !status.is_success() {
            let data = limited(response, 4096).await.unwrap_or_default();
            anyhow::bail!(
                "HTTP {}: {}",
                status.as_u16(),
                String::from_utf8_lossy(&data).trim()
            )
        }
        let raw = limited(response, LIMIT + 1)
            .await
            .context("read model list")?;
        ensure!(raw.len() <= LIMIT, "model list response is too large");
        let parsed: ModelList = serde_json::from_slice(&raw).context("parse model list")?;
        let data = parsed
            .data
            .context("model list response is missing the data array")?;
        let mut ids: Vec<_> = data
            .into_iter()
            .map(|m| m.id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    })
}

#[derive(Deserialize, Default)]
struct Message {
    #[serde(default)]
    content: String,
}
#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    message: Message,
}
#[derive(Deserialize)]
struct Answers {
    choices: Option<Vec<Choice>>,
}

pub fn vision(
    cfg: &Provider,
    img: &RgbaImage,
    task: Vision,
    target: &str,
    stop: &Cancel,
) -> Result<String> {
    ensure!(
        !cfg.base_url.trim().is_empty() && !cfg.model.trim().is_empty(),
        "请先在「设置 → 识别与 AI」配置 OpenAI 兼容视觉接口（支持 OpenAI / Gemini / Qwen-VL / 本地 Ollama）"
    );
    ensure!(img.width() > 0 && img.height() > 0, "ai: nil image");
    stop.check()?;
    let url = endpoint(&cfg.base_url, false)?;
    let mut encoded = String::from("data:image/jpeg;base64,");
    STANDARD.encode_string(export::jpeg(img, 88)?, &mut encoded);
    let payload = serde_json::to_vec(&json!({
        "model":cfg.model,
        "messages":[{"role":"user","content":[
            {"type":"text","text":task.prompt(target)},
            {"type":"image_url","image_url":{"url":encoded}}
        ]}],
        "temperature":0.1
    }))?;
    drop(encoded);
    http::run(stop, async {
        let req = http::client(60)?
            .post(url)
            .header("Content-Type", "application/json")
            .body(payload);
        let response = authorize(req, cfg)
            .send()
            .await
            .map_err(reqwest::Error::without_url)
            .context("AI 请求失败")?;
        let status = response.status().as_u16();
        let data = limited(response, LIMIT).await?;
        ensure!(
            status < 300,
            "AI 接口返回 HTTP {status}: {}",
            String::from_utf8_lossy(&data).trim()
        );
        let answers: Answers = serde_json::from_slice(&data).context("解析 AI 响应失败")?;
        let first = answers
            .choices
            .and_then(|v| v.into_iter().next())
            .context("AI 未返回识别内容")?;
        Ok(first.message.content.trim().to_owned())
    })
}

#[cfg(test)]
mod checks;
