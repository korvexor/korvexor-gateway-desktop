use serde::{Deserialize, Serialize};

pub const GATEWAY_ROOT: &str = "https://api.korvexor.cn";
pub const AUTO_MODEL: &str = "korvexor/auto";
pub const CLAUDE_AUTO_MODEL: &str = "korvexor/claude-auto";
pub(crate) const CODEX_CATALOG_PATH: &str = "/v1/codex-models";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InferenceReport {
    pub model: String,
    pub latency_ms: u64,
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
fn has_codex_auto_catalog(status: u16, body: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Model {
        slug: String,
        display_name: String,
        supported_in_api: bool,
        visibility: String,
    }

    #[derive(Deserialize)]
    struct Catalog {
        models: Vec<Model>,
    }

    status == 200
        && serde_json::from_slice::<Catalog>(body).is_ok_and(|catalog| {
            catalog.models.iter().any(|model| {
                model.slug == AUTO_MODEL
                    && model.display_name == "Auto"
                    && model.supported_in_api
                    && model.visibility == "list"
            })
        })
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub(crate) fn supports_codex_auto_catalog(key: &str) -> bool {
    use std::io::Read;
    use std::time::Duration;

    const LIMIT: u64 = 262_144;
    let Ok(http) = gateway_http(Duration::from_secs(5)) else {
        return false;
    };
    let Ok(response) = http
        .get(format!("{GATEWAY_ROOT}{CODEX_CATALOG_PATH}"))
        .bearer_auth(key)
        .send()
    else {
        return false;
    };
    let status = response.status().as_u16();
    let mut body = Vec::new();
    status == 200
        && response.take(LIMIT + 1).read_to_end(&mut body).is_ok()
        && body.len() as u64 <= LIMIT
        && has_codex_auto_catalog(status, &body)
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
fn gateway_http(timeout: std::time::Duration) -> Result<reqwest::blocking::Client, reqwest::Error> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn native_catalog_requires_a_visible_auto_entry_for_api_use() {
        let native = br#"{"models":[{"slug":"korvexor/auto","display_name":"Auto","supported_in_api":true,"visibility":"list"}]}"#;
        assert!(has_codex_auto_catalog(200, native));
        assert!(!has_codex_auto_catalog(404, native));
        assert!(!has_codex_auto_catalog(
            200,
            br#"{"data":[{"id":"korvexor/auto"}]}"#
        ));
        assert!(!has_codex_auto_catalog(200, br#"{"models":[{"slug":"korvexor/auto","display_name":"Auto","supported_in_api":true,"visibility":"hide"}]}"#));
    }
}

const ERROR_DETAIL_MAX_CHARS: usize = 160;

fn sanitize_error_text(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for ch in raw.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut truncated: String = text.chars().take(keep).collect();
    truncated.push('…');
    truncated
}

fn extract_error_detail(body: &[u8]) -> Option<String> {
    if body.is_empty() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let error_obj = value.get("error");
    let raw_message = error_obj
        .and_then(|e| e.get("message").and_then(serde_json::Value::as_str))
        .or_else(|| value.get("message").and_then(serde_json::Value::as_str))
        .map(sanitize_error_text)
        .filter(|s| !s.is_empty());
    let raw_code = error_obj
        .and_then(|e| {
            e.get("code")
                .and_then(serde_json::Value::as_str)
                .or_else(|| e.get("type").and_then(serde_json::Value::as_str))
        })
        .or_else(|| value.get("code").and_then(serde_json::Value::as_str))
        .map(sanitize_error_text)
        .filter(|s| !s.is_empty());

    let combined = match (raw_code, raw_message) {
        (Some(code), Some(msg)) => {
            if msg.contains(&code) {
                msg
            } else {
                format!("{code}: {msg}")
            }
        }
        (None, Some(msg)) => msg,
        (Some(code), None) => code,
        (None, None) => return None,
    };
    Some(truncate_chars(&combined, ERROR_DETAIL_MAX_CHARS))
}

pub fn evaluate_inference(protocol: Protocol, status: u16, body: &[u8]) -> Result<(), String> {
    if status != 200 {
        let base = match status {
            401 => "Gateway 推理测试返回 HTTP 401（API Key 无效或已撤销）".to_string(),
            402 => "Gateway 推理测试返回 HTTP 402（额度不足，请兑换 CDK 或升级套餐）".to_string(),
            429 => "Gateway 推理测试返回 HTTP 429（请求过于频繁，请稍后重试）".to_string(),
            _ => format!("Gateway 推理测试返回 HTTP {status}"),
        };
        return Err(match extract_error_detail(body) {
            Some(detail) => format!("{base}：{detail}"),
            None => base,
        });
    }
    let response: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "Gateway 推理响应无效")?;
    fn has_text(value: &serde_json::Value, kind: &str) -> bool {
        value.as_array().is_some_and(|items| {
            items.iter().any(|item| {
                item["type"] == kind
                    && item["text"]
                        .as_str()
                        .is_some_and(|text| !text.trim().is_empty())
            })
        })
    }
    fn has_chat_content(value: &serde_json::Value) -> bool {
        if let Some(text) = value.as_str() {
            return !text.trim().is_empty();
        }
        value.as_array().is_some_and(|parts| {
            parts.iter().any(|part| {
                part["text"]
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty())
            })
        })
    }
    let valid = match protocol {
        Protocol::Responses => {
            response["object"] == "response"
                && response["status"] == "completed"
                && response["output"].as_array().is_some_and(|items| {
                    items.iter().any(|item| {
                        item["type"] == "message" && has_text(&item["content"], "output_text")
                    })
                })
        }
        Protocol::Messages => {
            response["type"] == "message" && has_text(&response["content"], "text")
        }
        Protocol::ChatCompletions => response["choices"].as_array().is_some_and(|choices| {
            choices
                .iter()
                .any(|choice| has_chat_content(&choice["message"]["content"]))
        }),
    };
    if !valid {
        return Err("Gateway 未返回完整的模型文本，请检查模型与余额".into());
    }
    Ok(())
}

pub fn build_inference_probe_request(
    protocol: Protocol,
    model: &str,
) -> (&'static str, serde_json::Value) {
    match protocol {
        Protocol::Responses => (
            "/v1/responses",
            serde_json::json!({
                "model": model,
                "input": [{
                    "type": "message",
                    "role": "user",
                    "content": [{
                        "type": "input_text",
                        "text": "Reply with OK.",
                    }],
                }],
                "max_output_tokens": 128,
                "store": false,
            }),
        ),
        Protocol::Messages => (
            "/v1/messages",
            serde_json::json!({
                "model": model,
                "messages": [{"role": "user", "content": "Reply with OK."}],
                "max_tokens": 128,
            }),
        ),
        Protocol::ChatCompletions => (
            "/v1/chat/completions",
            serde_json::json!({
                "model": model,
                "messages": [{"role": "user", "content": "Reply with OK."}],
                "max_tokens": 128,
                "stream": false,
            }),
        ),
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub(crate) fn test_inference(
    protocol: Protocol,
    key: &str,
    model: &str,
) -> Result<InferenceReport, String> {
    use std::io::Read;
    use std::time::{Duration, Instant};

    validate_key(key)?;
    let http = gateway_http(Duration::from_secs(30)).map_err(|_| "无法初始化 Gateway 连接")?;
    let (path, body) = build_inference_probe_request(protocol, model);
    let mut request = http
        .post(format!("{GATEWAY_ROOT}{path}"))
        .bearer_auth(key)
        .header("Content-Type", "application/json")
        .body(body.to_string());
    if matches!(protocol, Protocol::Messages) {
        request = request
            .header("anthropic-version", "2023-06-01")
            .header("X-Korvexor-Protocol", "anthropic");
    }
    let started = Instant::now();
    let response = request
        .send()
        .map_err(|_| "Gateway 推理测试超时或连接失败")?;
    const ERROR_BODY_LIMIT: u64 = 8_192;
    let status = response.status().as_u16();
    let mut payload = Vec::new();
    if status == 200 {
        response
            .take(1_048_577)
            .read_to_end(&mut payload)
            .map_err(|_| "无法读取 Gateway 推理响应")?;
        if payload.len() > 1_048_576 {
            return Err("Gateway 推理响应超出预期长度".into());
        }
    } else {
        let _ = response.take(ERROR_BODY_LIMIT).read_to_end(&mut payload);
    }
    let latency_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    evaluate_inference(protocol, status, &payload)?;
    let resolved_model = serde_json::from_slice::<serde_json::Value>(&payload)
        .ok()
        .and_then(|value| value["model"].as_str().map(str::to_owned))
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| model.to_owned());
    Ok(InferenceReport {
        model: resolved_model,
        latency_ms,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Responses,
    Messages,
    ChatCompletions,
}

pub fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("请输入有效的 Gateway API Key".into());
    }
    Ok(())
}

pub fn choose_model(protocol: Protocol, ids: &[&str]) -> Result<String, String> {
    ids.contains(&AUTO_MODEL)
        .then(|| match protocol {
            Protocol::Responses | Protocol::ChatCompletions => AUTO_MODEL.to_owned(),
            Protocol::Messages => CLAUDE_AUTO_MODEL.to_owned(),
        })
        .ok_or_else(|| "当前 Key 无法使用自动选型，请检查 Gateway 中的可用模型".into())
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct KeyCheck {
    pub authentication: String,
    pub state: String,
    pub model: Option<String>,
    pub message: String,
}

impl KeyCheck {
    fn new(authentication: &str, state: &str, model: Option<String>, message: &str) -> Self {
        Self {
            authentication: authentication.into(),
            state: state.into(),
            model,
            message: message.into(),
        }
    }
}

pub fn evaluate_model_catalog(
    protocol: Protocol,
    required_model: Option<&str>,
    status: u16,
    body: &[u8],
) -> KeyCheck {
    #[derive(Deserialize)]
    struct Model {
        id: String,
    }

    #[derive(Deserialize)]
    struct Models {
        data: Vec<Model>,
    }

    match status {
        200 => {}
        401 => return KeyCheck::new("rejected", "rejected", None, "Gateway API Key 无效或已撤销"),
        403 => return KeyCheck::new("unknown", "rejected", None, "Gateway 拒绝访问模型目录"),
        429 => return KeyCheck::new("unknown", "error", None, "Gateway 请求过多，请稍后重试"),
        status => {
            return KeyCheck::new(
                "unknown",
                "error",
                None,
                &format!("Gateway 模型目录返回 HTTP {status}"),
            );
        }
    }
    let Ok(models) = serde_json::from_slice::<Models>(body) else {
        return KeyCheck::new("unknown", "error", None, "Gateway 模型目录响应无效");
    };
    let ids = models
        .data
        .iter()
        .map(|model| model.id.as_str())
        .collect::<Vec<_>>();
    let chosen = match required_model {
        None | Some(AUTO_MODEL) => choose_model(protocol, &ids),
        Some(CLAUDE_AUTO_MODEL) if matches!(protocol, Protocol::Messages) => {
            choose_model(protocol, &ids)
        }
        Some(model)
            if ids
                .iter()
                .any(|id| *id == model || id.strip_prefix("korvexor/") == Some(model)) =>
        {
            Ok(model.to_owned())
        }
        Some(_) => Err("Key 未开放客户端当前配置的模型".into()),
    };
    match chosen {
        Ok(model) => KeyCheck::new("accepted", "verified", Some(model), "Gateway 连接可用"),
        Err(message) => KeyCheck::new("accepted", "model_unavailable", None, &message),
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub(crate) fn probe(protocol: Protocol, key: &str, required: Option<&str>) -> KeyCheck {
    use std::io::Read;
    use std::time::Duration;

    if let Err(message) = validate_key(key) {
        return KeyCheck::new("unchecked", "rejected", None, &message);
    }
    let Ok(http) = gateway_http(Duration::from_secs(12)) else {
        return KeyCheck::new("unknown", "error", None, "无法初始化 Gateway 连接");
    };
    let mut request = http
        .get(format!("{GATEWAY_ROOT}/v1/models"))
        .bearer_auth(key);
    // 自动路由模型在 Gateway 的 OpenAI 形态目录中发布。实际推理仍走客户端对应协议。
    if matches!(protocol, Protocol::Messages)
        && required.is_some_and(|model| !matches!(model, AUTO_MODEL | CLAUDE_AUTO_MODEL))
    {
        request = request
            .header("anthropic-version", "2023-06-01")
            .header("X-Korvexor-Protocol", "anthropic");
    }
    let Ok(response) = request.send() else {
        return KeyCheck::new("unknown", "error", None, "无法连接 Gateway");
    };
    const LIMIT: u64 = 1_048_576;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    if status == 200
        && (response.take(LIMIT + 1).read_to_end(&mut body).is_err() || body.len() as u64 > LIMIT)
    {
        return KeyCheck::new("unknown", "error", None, "无法读取 Gateway 模型目录");
    }
    let report = evaluate_model_catalog(protocol, required, status, &body);
    if report.model.as_deref() == Some(key) {
        return KeyCheck::new(
            "accepted",
            "model_unavailable",
            None,
            "Gateway 未返回可用的兼容模型 ID",
        );
    }
    report
}
