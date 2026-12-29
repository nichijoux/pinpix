use super::*;
use crate::{
    diagnostics::remote_error,
    http::mock::{Server, reply},
    settings::{Profile, Settings},
};

#[test]
fn model_endpoints_and_auth() {
    let server = Server::new(|_, _| {
        reply(
            200,
            r#"{"data":[{"id":"z-vision"},{"id":" a-vision "},{"id":"z-vision"},{"id":""},{"id":"  "}]}"#,
        )
    });
    for (i, suffix) in [
        "/v1",
        "/v1/",
        "/v1/chat/completions/",
        "/v1/models",
        "/v1?tenant=demo",
    ]
    .iter()
    .enumerate()
    {
        let cfg = Provider {
            base_url: format!(" {}{suffix} ", server.url()),
            api_key: if i == 1 { " " } else { "  fixture " }.into(),
            model: String::new(),
        };
        assert_eq!(
            list(&cfg, &Cancel::default()).unwrap(),
            ["a-vision", "z-vision"]
        );
        let requests = server.requests();
        assert_eq!(requests.len(), i + 1);
        let head = requests[i].head.to_lowercase();
        assert!(head.starts_with(if i == 4 {
            "get /v1/models?tenant=demo http"
        } else {
            "get /v1/models http"
        }));
        assert!(head.contains("accept: application/json"));
        assert_eq!(head.contains("authorization: bearer fixture"), i != 1);
        if i == 1 {
            assert!(!head.contains("authorization:"))
        }
    }
}
#[test]
fn model_list_protocol_failures() {
    for (code, body, msg) in [
        (200, r#"{"data":[]}"#, ""),
        (200, "{}", "missing the data array"),
        (200, r#"{"data":null}"#, "missing the data array"),
        (200, "<html>", "parse model list"),
        (401, "bad", "HTTP 401"),
        (404, "bad", "HTTP 404"),
        (503, "unavailable", "HTTP 503"),
        (200, &" ".repeat(LIMIT + 1), "too large"),
    ] {
        let body = body.to_owned();
        let server = Server::new(move |_, _| reply(code, &body));
        let result = list(
            &Provider {
                base_url: server.url(),
                ..Default::default()
            },
            &Cancel::default(),
        );
        if msg.is_empty() {
            assert!(result.unwrap().is_empty())
        } else {
            assert!(result.unwrap_err().to_string().contains(msg))
        }
    }
    for url in ["", "localhost:11434/v1", "ftp://example.com/v1", "://bad"] {
        assert!(
            list(
                &Provider {
                    base_url: url.into(),
                    ..Default::default()
                },
                &Cancel::default()
            )
            .is_err()
        );
    }
    let stop = Cancel::default();
    stop.cancel();
    assert_eq!(
        list(
            &Provider {
                base_url: "http://127.0.0.1:1".into(),
                ..Default::default()
            },
            &stop
        )
        .unwrap_err()
        .to_string(),
        "cancelled"
    );
}
#[test]
fn manual_model_survives_refresh_and_stale_responses() {
    let mut p = Profile {
        id: "agent".into(),
        name: "first".into(),
        config: Provider {
            base_url: "http://127.0.0.1:1".into(),
            api_key: "fixt".into(),
            model: "custom-manual-model".into(),
        },
    };
    let mut catalog = Catalog::default();
    let old = catalog.begin(&p).unwrap();
    assert!(catalog.begin(&p).is_none());
    p.config.base_url = "http://127.0.0.1:2".into();
    assert!(catalog.get(&p).is_none());
    let current = catalog.begin(&p).unwrap();
    p.config.model = "manually changed".into();
    assert!(catalog.get(&p).unwrap().loading);
    catalog.finish(current, Ok(vec!["new-model".to_owned()]));
    let mut other = p.clone();
    other.id = "another".into();
    assert!(catalog.get(&other).is_none());
    other = p.clone();
    other.config.api_key = "other".into();
    assert!(catalog.get(&other).is_none());
    catalog.finish(old, Ok(vec!["stale".to_owned()]));
    assert_eq!(catalog.get(&p).unwrap().models, ["new-model"]);
    let retry = catalog.begin(&p).unwrap();
    catalog.finish(retry, Err(anyhow::anyhow!("HTTP 401")));
    let state = catalog.get(&p).unwrap();
    assert!(!state.loading && state.fetched);
    assert_eq!(state.error, "HTTP 401");
    assert_eq!(state.models, ["new-model"]);
    assert_eq!(p.config.model, "manually changed");
    let pending = catalog.begin(&p).unwrap();
    catalog.forget(&p.id);
    catalog.finish(pending, Ok(vec!["retired".into()]));
    assert!(catalog.get(&p).is_none());
}
#[test]
fn vision_prompts_and_first_choice() {
    let data: serde_json::Value =
        serde_json::from_str(include_str!("../../testdata/behavior/vision.json")).unwrap();
    assert_eq!(json!(LANGUAGES), data["languages"]);
    let tasks = data["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 5);
    let response = data["response"].to_string();
    let server = Server::new(move |_, _| reply(200, &response));
    let img = RgbaImage::from_pixel(32, 24, image::Rgba([202, 33, 47, 255]));
    for (i, test) in tasks.iter().enumerate() {
        let (suffix, key) = if i % 2 == 0 {
            ("/v1///", "  ")
        } else {
            ("/v1/chat/completions/", " local-fixture ")
        };
        let cfg = Provider {
            base_url: format!(" {}{suffix} ", server.url()),
            model: "fixture-vision".into(),
            api_key: key.into(),
        };
        let task = serde_json::from_value(test["task"].clone()).unwrap();
        let result = vision(
            &cfg,
            &img,
            task,
            test["target"].as_str().unwrap_or_default(),
            &Cancel::default(),
        )
        .unwrap();
        assert_eq!(result, data["result"]);
        let requests = server.requests();
        assert_eq!(requests.len(), i + 1);
        let head = requests[i].head.to_lowercase();
        assert!(head.starts_with("post /v1/chat/completions http"));
        assert!(head.contains("content-type: application/json"));
        if i % 2 == 0 {
            assert!(!head.contains("authorization:"))
        } else {
            assert!(head.contains("authorization: bearer local-fixture"))
        }
        let req: serde_json::Value = serde_json::from_slice(&requests[i].body).unwrap();
        assert_eq!(req["model"], "fixture-vision");
        assert_eq!(req["temperature"], 0.1);
        assert_eq!(req["messages"].as_array().unwrap().len(), 1);
        assert_eq!(req["messages"][0]["role"], "user");
        let parts = req["messages"][0]["content"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(parts[0]["text"], test["prompt"]);
        assert_eq!(parts[1]["type"], "image_url");
        let jpg = STANDARD
            .decode(
                parts[1]["image_url"]["url"]
                    .as_str()
                    .unwrap()
                    .strip_prefix("data:image/jpeg;base64,")
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(jpg, export::jpeg(&img, 88).unwrap());
        let decoded = image::load_from_memory(&jpg).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), img.dimensions());
        let [r, g, b, _] = decoded[(12, 8)].0;
        assert!(r >= 198 && g <= 37 && b <= 51);
    }
}
#[test]
fn vision_failures_and_safe_logs() {
    let img = RgbaImage::new(8, 8);
    let device = |base_url| Provider {
        base_url,
        model: "test".into(),
        api_key: "request-only-sentinel".into(),
    };
    for (code, body, msg) in [
        (200, r#"{"choices":[]}"#, "未返回识别内容"),
        (200, "<html>", "解析 AI 响应失败"),
        (
            200,
            r#"{"choices":[{"message":{"content":[1]}}]}"#,
            "解析 AI 响应失败",
        ),
        (
            200,
            &format!(
                "{}{}",
                " ".repeat(LIMIT),
                r#"{"choices":[{"message":{"content":"late"}}]}"#
            ),
            "解析 AI 响应失败",
        ),
        (
            429,
            " response-only-sentinel ",
            "HTTP 429: response-only-sentinel",
        ),
        (200, r#"{"choices":[{"message":{"content":"  "}}]}"#, ""),
    ] {
        let body = body.to_owned();
        let server = Server::new(move |_, _| reply(code, &body));
        let got = vision(
            &device(server.url()),
            &img,
            Vision::Table,
            "",
            &Cancel::default(),
        );
        if msg.is_empty() {
            assert_eq!(got.unwrap(), "")
        } else {
            let err = got.unwrap_err();
            assert!(err.to_string().contains(msg));
            let brief = remote_error(&err);
            assert!(!brief.contains("sentinel"));
            if code == 429 {
                assert_eq!(brief, "HTTP 429")
            }
        }
    }
    let stop = Cancel::default();
    let cfg = device("http://127.0.0.1:1/v1".to_string());
    assert!(
        vision(&Provider::default(), &img, Vision::Formula, "", &stop)
            .unwrap_err()
            .to_string()
            .contains("配置")
    );
    assert!(
        vision(&cfg, &RgbaImage::new(0, 0), Vision::Formula, "", &stop)
            .unwrap_err()
            .to_string()
            .contains("nil image")
    );
    stop.cancel();
    assert_eq!(
        remote_error(&vision(&cfg, &img, Vision::Document, "", &stop).unwrap_err()),
        "request canceled"
    );
    assert_eq!(
        remote_error(&anyhow::Error::new(std::io::Error::from(
            std::io::ErrorKind::TimedOut
        ))),
        "request timed out"
    );
    assert_eq!(
        remote_error(&anyhow::anyhow!("HTTP 401: synthetic secret")),
        "HTTP 401"
    );
    assert_eq!(
        remote_error(&anyhow::anyhow!(
            "Post https://example.invalid/?key=synthetic: body"
        )),
        "remote request failed"
    );
}
#[test]
fn two_providers_finish_out_of_order() {
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel();
    let first = Server::new(move |_, _| {
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        reply(200, r#"{"choices":[{"message":{"content":"first"}}]}"#)
    });
    let second =
        Server::new(|_, _| reply(200, r#"{"choices":[{"message":{"content":"second"}}]}"#));
    let mut s = Settings::defaults(".".into());
    let sample = RgbaImage::new(20, 18);
    s.active_mut().config.base_url = first.url();
    let old = s.active_mut().config.clone();
    std::thread::scope(|scope| {
        let work = scope.spawn(|| {
            vision(
                &old,
                &sample,
                Vision::Translate,
                "日本語",
                &Cancel::default(),
            )
            .unwrap()
        });
        let now = std::time::Instant::now();
        while first.requests().is_empty() {
            assert!(now.elapsed().as_secs() < 4);
            std::thread::yield_now();
        }
        s.active_ai_profile_id = s.ai_profiles[1].id.clone();
        s.active_mut().config.base_url = second.url();
        s.repair();
        assert_eq!(
            vision(
                &s.ai,
                &sample,
                Vision::Translate,
                "English",
                &Cancel::default()
            )
            .unwrap(),
            "second"
        );
        tx.send(()).unwrap();
        assert_eq!(work.join().unwrap(), "first");
        assert_eq!(s.ai.base_url, second.url());
    });
    assert!(String::from_utf8_lossy(&first.requests()[0].body).contains("日本語"));
    assert!(String::from_utf8_lossy(&second.requests()[0].body).contains("English"));
}
