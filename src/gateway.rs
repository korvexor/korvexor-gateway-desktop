pub const GATEWAY_ROOT: &str = "https://api.korvexor.cn";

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
            .find(|id| id.starts_with("claude-"))
            .map(str::to_owned)
            .ok_or_else(|| "Key 未开放 Claude Desktop 可识别的模型".into()),
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub(crate) fn probe(protocol: Protocol, key: &str) -> Result<String, String> {
    use reqwest::blocking::Client;
    use serde::Deserialize;
    use std::io::Read;
    use std::time::Duration;

    #[derive(Deserialize)]
    struct Model {
        id: String,
    }

    #[derive(Deserialize)]
    struct Models {
        data: Vec<Model>,
    }

    validate_key(key)?;
    let http = Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "无法初始化 Gateway 连接")?;
    let mut request = http
        .get(format!("{GATEWAY_ROOT}/v1/models"))
        .bearer_auth(key);
    if let Protocol::Messages = protocol {
        request = request.header("anthropic-version", "2023-06-01");
    }
    let response = request.send().map_err(|_| "无法连接 Gateway")?;
    match response.status().as_u16() {
        200 => {}
        401 => return Err("Gateway API Key 无效或已撤销".into()),
        403 => return Err("Gateway API Key 无权访问模型目录".into()),
        429 => return Err("Gateway 请求过多，请稍后重试".into()),
        status => return Err(format!("Gateway 模型目录返回 HTTP {status}")),
    }
    let models: Models = serde_json::from_reader(response.take(1_048_576))
        .map_err(|_| "Gateway 模型目录响应无效")?;
    let ids = models
        .data
        .iter()
        .map(|model| model.id.as_str())
        .collect::<Vec<_>>();
    choose_model(protocol, &ids)
}
