use serde::{Deserialize, Serialize};

pub const GATEWAY_ROOT: &str = "https://api.korvexor.cn";

pub fn evaluate_inference(protocol: Protocol, status: u16, body: &[u8]) -> Result<(), String> {
    if status != 200 {
        return Err(format!("Gateway 推理测试返回 HTTP {status}"));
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
    };
    if !valid {
        return Err("Gateway 未返回完整的模型文本，请检查模型与余额".into());
    }
    Ok(())
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub(crate) fn test_inference(protocol: Protocol, key: &str, model: &str) -> Result<(), String> {
    use reqwest::blocking::Client;
    use std::io::Read;
    use std::time::Duration;

    validate_key(key)?;
    let http = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "无法初始化 Gateway 连接")?;
    let (path, body) = match protocol {
        Protocol::Responses => (
            "/v1/responses",
            serde_json::json!({
                "model":model, "input":"Reply with OK.", "max_output_tokens":64, "store":false,
            }),
        ),
        Protocol::Messages => (
            "/v1/messages",
            serde_json::json!({
                "model":model, "messages":[{"role":"user","content":"Reply with OK."}], "max_tokens":32,
            }),
        ),
    };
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
    let response = request
        .send()
        .map_err(|_| "Gateway 推理测试超时或连接失败")?;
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
    }
    evaluate_inference(protocol, status, &payload)
}

#[derive(Clone, Copy)]
pub enum Protocol {
    Responses,
    Messages,
}

pub fn validate_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > 4096 || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("请输入有效的 Gateway API Key".into());
    }
    Ok(())
}

pub fn choose_model(protocol: Protocol, ids: &[&str]) -> Result<String, String> {
    match protocol {
        Protocol::Responses => {
            let candidates = [
                "gpt-6-sol",
                "gpt-5.4",
                "gpt-5.3-codex",
                "gpt-5.2-codex",
                "gpt-5-codex",
            ];
            candidates
                .into_iter()
                .find(|&candidate| {
                    ids.iter()
                        .any(|id| id.strip_prefix("korvexor/").unwrap_or(id) == candidate)
                })
                .map(str::to_owned)
                .ok_or_else(|| "Key 未开放首版支持的 Codex 模型".into())
        }
        Protocol::Messages => ids
            .iter()
            .copied()
            .find(|id| {
                id.starts_with("claude-")
                    && (8..=128).contains(&id.len())
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte))
            })
            .map(str::to_owned)
            .ok_or_else(|| "Key 未开放 Claude Desktop 可识别的模型".into()),
    }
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
        Some(model)
            if ids
                .iter()
                .any(|id| id.strip_prefix("korvexor/").unwrap_or(id) == model) =>
        {
            Ok(model.to_owned())
        }
        Some(_) => Err("Key 未开放客户端当前配置的模型".into()),
        None => choose_model(protocol, &ids),
    };
    match chosen {
        Ok(model) => KeyCheck::new(
            "accepted",
            "verified",
            Some(model),
            "Gateway Key 验证通过，模型目录包含兼容模型",
        ),
        Err(message) => KeyCheck::new("accepted", "model_unavailable", None, &message),
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub(crate) fn probe(protocol: Protocol, key: &str, required: Option<&str>) -> KeyCheck {
    use reqwest::blocking::Client;
    use std::io::Read;
    use std::time::Duration;

    if let Err(message) = validate_key(key) {
        return KeyCheck::new("unchecked", "rejected", None, &message);
    }
    let Ok(http) = Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
    else {
        return KeyCheck::new("unknown", "error", None, "无法初始化 Gateway 连接");
    };
    let mut request = http
        .get(format!("{GATEWAY_ROOT}/v1/models"))
        .bearer_auth(key);
    if let Protocol::Messages = protocol {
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
