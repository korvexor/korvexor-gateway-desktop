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
fn diagnose_codex_auto_catalog(status: u16, body: &[u8]) -> Result<(), String> {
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

    if status != 200 {
        return Err(format!(
            "Codex 模型目录接口 {CODEX_CATALOG_PATH} 返回 HTTP {status}，未写入 model_catalog_url"
        ));
    }
    let catalog = serde_json::from_slice::<Catalog>(body).map_err(|_| {
        format!(
            "Codex 模型目录接口 {CODEX_CATALOG_PATH} 响应格式不兼容（缺少 models/visibility 等必需字段），未写入 model_catalog_url"
        )
    })?;
    let has_auto = catalog.models.iter().any(|model| {
        model.slug == AUTO_MODEL
            && model.display_name == "Auto"
            && model.supported_in_api
            && model.visibility == "list"
    });
    if has_auto {
        Ok(())
    } else {
        Err(format!(
            "Codex 模型目录接口 {CODEX_CATALOG_PATH} 缺少可见的 {AUTO_MODEL} 条目，未写入 model_catalog_url"
        ))
    }
}

#[cfg(test)]
fn has_codex_auto_catalog(status: u16, body: &[u8]) -> bool {
    diagnose_codex_auto_catalog(status, body).is_ok()
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub(crate) fn check_codex_auto_catalog(key: &str) -> Result<(), (Option<u16>, String)> {
    use std::io::Read;
    use std::time::Duration;

    const LIMIT: u64 = 262_144;
    let http = gateway_http().map_err(|err| (None, err))?;
    let response = http
        .get(format!("{GATEWAY_ROOT}{CODEX_CATALOG_PATH}"))
        .bearer_auth(key)
        .timeout(Duration::from_secs(5))
        .send()
        .map_err(|_| {
            (
                None,
                format!("请求 {CODEX_CATALOG_PATH} 失败（网络错误或超时），未写入 model_catalog_url"),
            )
        })?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err((
            Some(status),
            format!(
                "Codex 模型目录接口 {CODEX_CATALOG_PATH} 返回 HTTP {status}，未写入 model_catalog_url"
            ),
        ));
    }
    let mut body = Vec::new();
    if response.take(LIMIT + 1).read_to_end(&mut body).is_err() || body.len() as u64 > LIMIT {
        return Err((
            Some(status),
            format!("读取 {CODEX_CATALOG_PATH} 响应失败或超出体积上限，未写入 model_catalog_url"),
        ));
    }
    diagnose_codex_auto_catalog(status, &body).map_err(|msg| (Some(status), msg))
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
static SHARED_GATEWAY_HTTP: std::sync::OnceLock<Result<reqwest::blocking::Client, String>> =
    std::sync::OnceLock::new();

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
fn gateway_http() -> Result<&'static reqwest::blocking::Client, String> {
    SHARED_GATEWAY_HTTP
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .https_only(true)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(std::time::Duration::from_secs(15))
                .build()
                .map_err(|_| "无法初始化 Gateway 连接".into())
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
pub(crate) const INFERENCE_RETRY_BACKOFF: std::time::Duration =
    std::time::Duration::from_millis(500);

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InferenceTransportErrorKind {
    Timeout,
    Connect,
    ConnectionResetOrEof,
    BodyOrDecode,
    Transport,
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
impl InferenceTransportErrorKind {
    pub(crate) fn is_retryable(self) -> bool {
        matches!(self, Self::Connect | Self::ConnectionResetOrEof)
    }

    pub(crate) fn format_message(self, elapsed_ms: u64, retried: bool) -> String {
        let retry_note = if retried {
            "（已自动重试 1 次）"
        } else {
            ""
        };
        match self {
            Self::Timeout => format!(
                "Gateway 推理测试超时（耗时 {elapsed_ms} ms）{retry_note}，请稍后重试或检查网络"
            ),
            Self::Connect => format!(
                "无法连接 Gateway（连接或 TLS 握手失败，耗时 {elapsed_ms} ms）{retry_note}，请检查网络或代理设置"
            ),
            Self::ConnectionResetOrEof => format!(
                "Gateway 连接被中断或重置（耗时 {elapsed_ms} ms）{retry_note}，请稍后重试"
            ),
            Self::BodyOrDecode => {
                format!("读取 Gateway 推理响应失败（耗时 {elapsed_ms} ms）{retry_note}")
            }
            Self::Transport => format!(
                "Gateway 推理请求传输失败（耗时 {elapsed_ms} ms）{retry_note}，请稍后重试"
            ),
        }
    }
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
pub(crate) fn classify_transport_error_flags(
    is_timeout: bool,
    is_connect: bool,
    is_body_or_decode: bool,
    detail_lower: &str,
) -> InferenceTransportErrorKind {
    if is_timeout {
        return InferenceTransportErrorKind::Timeout;
    }
    if is_connect {
        return InferenceTransportErrorKind::Connect;
    }
    const RESET_MARKERS: &[&str] = &[
        "connection reset",
        "broken pipe",
        "unexpected eof",
        "connection closed",
        "connection aborted",
        "reset by peer",
        "forcibly closed",
        "incomplete message",
        "eof",
    ];
    if RESET_MARKERS
        .iter()
        .any(|marker| detail_lower.contains(marker))
    {
        return InferenceTransportErrorKind::ConnectionResetOrEof;
    }
    if is_body_or_decode {
        return InferenceTransportErrorKind::BodyOrDecode;
    }
    InferenceTransportErrorKind::Transport
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
fn classify_reqwest_error(error: &reqwest::Error) -> InferenceTransportErrorKind {
    use std::error::Error as StdError;
    use std::io::ErrorKind;

    if error.is_timeout() {
        return InferenceTransportErrorKind::Timeout;
    }
    if error.is_connect() {
        return InferenceTransportErrorKind::Connect;
    }
    let mut source = error.source();
    while let Some(err) = source {
        if let Some(io_err) = err.downcast_ref::<std::io::Error>()
            && matches!(
                io_err.kind(),
                ErrorKind::ConnectionReset
                    | ErrorKind::ConnectionAborted
                    | ErrorKind::BrokenPipe
                    | ErrorKind::UnexpectedEof
            )
        {
            return InferenceTransportErrorKind::ConnectionResetOrEof;
        }
        source = err.source();
    }
    classify_transport_error_flags(
        false,
        false,
        error.is_body() || error.is_decode(),
        &error.to_string().to_ascii_lowercase(),
    )
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
pub(crate) fn run_with_single_retry<T, F, S>(
    mut attempt: F,
    mut sleep: S,
) -> Result<T, (InferenceTransportErrorKind, bool)>
where
    F: FnMut() -> Result<T, InferenceTransportErrorKind>,
    S: FnMut(std::time::Duration),
{
    match attempt() {
        Ok(val) => Ok(val),
        Err(kind) if kind.is_retryable() => {
            sleep(INFERENCE_RETRY_BACKOFF);
            attempt().map_err(|second_kind| (second_kind, true))
        }
        Err(kind) => Err((kind, false)),
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn native_catalog_requires_a_visible_auto_entry_for_api_use() {
        let native = br#"{"models":[{"slug":"korvexor/auto","display_name":"Auto","supported_in_api":true,"visibility":"list"}]}"#;
        assert!(has_codex_auto_catalog(200, native));
        assert!(!has_codex_auto_catalog(404, native));
        assert!(diagnose_codex_auto_catalog(404, native).unwrap_err().contains("HTTP 404"));
        assert!(!has_codex_auto_catalog(
            200,
            br#"{"data":[{"id":"korvexor/auto"}]}"#
        ));
        assert!(diagnose_codex_auto_catalog(200, br#"{"data":[{"id":"korvexor/auto"}]}"#)
            .unwrap_err()
            .contains("格式不兼容"));
        assert!(!has_codex_auto_catalog(200, br#"{"models":[{"slug":"korvexor/auto","display_name":"Auto","supported_in_api":true,"visibility":"hide"}]}"#));
        assert!(diagnose_codex_auto_catalog(
            200,
            br#"{"models":[{"slug":"korvexor/auto","display_name":"Auto","supported_in_api":true,"visibility":"hide"}]}"#
        )
        .unwrap_err()
        .contains("korvexor/auto"));
    }

    #[test]
    fn classifies_inference_transport_errors_and_formats_elapsed_ms() {
        assert_eq!(
            classify_transport_error_flags(true, false, false, "operation timed out"),
            InferenceTransportErrorKind::Timeout
        );
        assert_eq!(
            classify_transport_error_flags(false, true, false, "tcp connect error"),
            InferenceTransportErrorKind::Connect
        );
        assert_eq!(
            classify_transport_error_flags(false, false, false, "connection reset by peer"),
            InferenceTransportErrorKind::ConnectionResetOrEof
        );
        assert_eq!(
            classify_transport_error_flags(false, false, false, "unexpected eof during handshake"),
            InferenceTransportErrorKind::ConnectionResetOrEof
        );
        assert_eq!(
            classify_transport_error_flags(false, false, true, "error decoding response body"),
            InferenceTransportErrorKind::BodyOrDecode
        );
        assert_eq!(
            classify_transport_error_flags(false, false, false, "other transport error"),
            InferenceTransportErrorKind::Transport
        );

        assert!(!InferenceTransportErrorKind::Timeout.is_retryable());
        assert!(InferenceTransportErrorKind::Connect.is_retryable());
        assert!(InferenceTransportErrorKind::ConnectionResetOrEof.is_retryable());
        assert!(!InferenceTransportErrorKind::BodyOrDecode.is_retryable());
        assert!(!InferenceTransportErrorKind::Transport.is_retryable());

        let timeout_msg = InferenceTransportErrorKind::Timeout.format_message(60_120, false);
        assert!(timeout_msg.contains("超时"));
        assert!(timeout_msg.contains("60120 ms"));
        assert!(!timeout_msg.contains("已自动重试"));

        let connect_msg = InferenceTransportErrorKind::Connect.format_message(1_540, true);
        assert!(connect_msg.contains("连接"));
        assert!(connect_msg.contains("1540 ms"));
        assert!(connect_msg.contains("重试 1 次"));
    }

    #[test]
    fn single_retry_retries_transient_connect_and_reset_once_and_skips_timeout() {
        // Connect failure on attempt 1, success on attempt 2 -> succeeds after 1 backoff.
        let mut calls = 0usize;
        let mut sleeps = Vec::new();
        let res = run_with_single_retry(
            || {
                calls += 1;
                if calls == 1 {
                    Err(InferenceTransportErrorKind::Connect)
                } else {
                    Ok("ok")
                }
            },
            |d| sleeps.push(d),
        );
        assert_eq!(res, Ok("ok"));
        assert_eq!(calls, 2);
        assert_eq!(sleeps, vec![INFERENCE_RETRY_BACKOFF]);

        // Reset on both attempts -> returns second error with retried=true.
        let mut calls = 0usize;
        let mut sleeps = Vec::new();
        let res: Result<(), _> = run_with_single_retry(
            || {
                calls += 1;
                Err(InferenceTransportErrorKind::ConnectionResetOrEof)
            },
            |d| sleeps.push(d),
        );
        assert_eq!(
            res,
            Err((InferenceTransportErrorKind::ConnectionResetOrEof, true))
        );
        assert_eq!(calls, 2);
        assert_eq!(sleeps, vec![INFERENCE_RETRY_BACKOFF]);

        // Timeout -> does NOT retry.
        let mut calls = 0usize;
        let mut sleeps = Vec::new();
        let res: Result<(), _> = run_with_single_retry(
            || {
                calls += 1;
                Err(InferenceTransportErrorKind::Timeout)
            },
            |d| sleeps.push(d),
        );
        assert_eq!(res, Err((InferenceTransportErrorKind::Timeout, false)));
        assert_eq!(calls, 1);
        assert!(sleeps.is_empty());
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
    let http = gateway_http()?;
    let (path, body) = build_inference_probe_request(protocol, model);
    let url = format!("{GATEWAY_ROOT}{path}");
    let body_text = body.to_string();
    let total_started = Instant::now();
    let (response, attempt_started) = run_with_single_retry(
        || {
            let attempt_started = Instant::now();
            let mut request = http
                .post(&url)
                .bearer_auth(key)
                .header("Content-Type", "application/json")
                .timeout(Duration::from_secs(60))
                .body(body_text.clone());
            if matches!(protocol, Protocol::Messages) {
                request = request
                    .header("anthropic-version", "2023-06-01")
                    .header("X-Korvexor-Protocol", "anthropic");
            }
            request
                .send()
                .map(|resp| (resp, attempt_started))
                .map_err(|err| classify_reqwest_error(&err))
        },
        std::thread::sleep,
    )
    .map_err(|(kind, retried)| {
        let elapsed_ms = total_started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        kind.format_message(elapsed_ms, retried)
    })?;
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
    let latency_ms = attempt_started.elapsed().as_millis().min(u64::MAX as u128) as u64;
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
    let Ok(http) = gateway_http() else {
        return KeyCheck::new("unknown", "error", None, "无法初始化 Gateway 连接");
    };
    let mut request = http
        .get(format!("{GATEWAY_ROOT}/v1/models"))
        .bearer_auth(key)
        .timeout(Duration::from_secs(12));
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
