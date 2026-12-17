use super::{
    ACCOUNTS_ROOT, AccountSession, KeyCreateFetch, ParsedLogin, ParsedRegister, RefreshFetch,
    ResendResponse, SummaryFetch, is_valid_token, parse_key_create_response, parse_login_response,
    parse_refresh_response, parse_register_response, parse_resend_response, parse_summary_response,
    parse_verify_confirm_response,
};
use crate::gateway::GATEWAY_ROOT;
use serde_json::json;
use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

const RESPONSE_LIMIT: u64 = 65_536;
const TIMEOUT: Duration = Duration::from_secs(15);

static SHARED_HTTP_CLIENT: OnceLock<Result<reqwest::blocking::Client, String>> = OnceLock::new();

fn account_http() -> Result<&'static reqwest::blocking::Client, String> {
    SHARED_HTTP_CLIENT
        .get_or_init(|| {
            reqwest::blocking::Client::builder()
                .https_only(true)
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(TIMEOUT)
                .build()
                .map_err(|_| "无法初始化安全网络客户端".into())
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn map_transport_error(service: &str, error: &reqwest::Error) -> String {
    if error.is_timeout() {
        format!("连接{service}超时，请检查网络后重试")
    } else if error.is_connect() {
        format!("无法连接{service}，请检查网络或 TLS 证书环境后重试")
    } else {
        format!("请求{service}失败，请稍后重试")
    }
}

fn read_bounded_response(
    service: &str,
    response: reqwest::blocking::Response,
) -> Result<(u16, Vec<u8>), String> {
    let status = response.status().as_u16();
    let mut body = Vec::new();
    response
        .take(RESPONSE_LIMIT + 1)
        .read_to_end(&mut body)
        .map_err(|_| format!("无法读取{service}响应"))?;
    if body.len() as u64 > RESPONSE_LIMIT {
        return Err(format!("{service}响应超出预期长度"));
    }
    Ok((status, body))
}

fn send_json(
    service: &str,
    url: &str,
    bearer: Option<&str>,
    payload: &serde_json::Value,
) -> Result<(u16, Vec<u8>), String> {
    let http = account_http()?;
    let encoded = serde_json::to_string(payload).map_err(|_| format!("无法编码{service}请求"))?;
    let mut request = http
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(encoded);
    if let Some(token) = bearer {
        request = request.bearer_auth(token);
    }
    let response = request
        .send()
        .map_err(|error| map_transport_error(service, &error))?;
    read_bounded_response(service, response)
}

fn get_bearer(service: &str, url: &str, access_token: &str) -> Result<(u16, Vec<u8>), String> {
    let http = account_http()?;
    let response = http
        .get(url)
        .bearer_auth(access_token)
        .header("Accept", "application/json")
        .send()
        .map_err(|error| map_transport_error(service, &error))?;
    read_bounded_response(service, response)
}

pub fn register_personal(email: &str, password: &str) -> Result<ParsedRegister, String> {
    let url = format!("{ACCOUNTS_ROOT}/v1/auth/register/personal");
    let payload = json!({
        "email": email,
        "password": password,
    });
    let (status, body) = send_json("Korvexor 账号服务", &url, None, &payload)?;
    parse_register_response(email, status, &body)
}

pub fn verify_email(email: &str, code: &str) -> Result<AccountSession, String> {
    let url = format!("{ACCOUNTS_ROOT}/v1/auth/email-verify/confirm");
    let payload = json!({
        "email": email,
        "code": code,
    });
    let (status, body) = send_json("Korvexor 账号服务", &url, None, &payload)?;
    parse_verify_confirm_response(email, status, &body)
}

pub fn resend_code(email: &str) -> Result<ResendResponse, String> {
    let url = format!("{ACCOUNTS_ROOT}/v1/auth/email-verify/request");
    let payload = json!({
        "email": email,
    });
    let (status, body) = send_json("Korvexor 账号服务", &url, None, &payload)?;
    parse_resend_response(email, status, &body)
}

pub fn login(email: &str, password: &str) -> Result<ParsedLogin, String> {
    let url = format!("{ACCOUNTS_ROOT}/v1/auth/login");
    let payload = json!({
        "email": email,
        "password": password,
    });
    let (status, body) = send_json("Korvexor 账号服务", &url, None, &payload)?;
    parse_login_response(email, status, &body)
}

pub fn refresh(email: &str, refresh_token: &str) -> Result<RefreshFetch, String> {
    if !is_valid_token(refresh_token) {
        return Ok(RefreshFetch::Unauthorized);
    }
    let url = format!("{ACCOUNTS_ROOT}/v1/auth/refresh");
    let payload = json!({
        "refreshToken": refresh_token,
    });
    let (status, body) = send_json("Korvexor 账号服务", &url, None, &payload)?;
    parse_refresh_response(email, status, &body)
}

pub fn fetch_desktop_summary(email: &str, access_token: &str) -> Result<SummaryFetch, String> {
    if !is_valid_token(access_token) {
        return Ok(SummaryFetch::Unauthorized);
    }
    let url = format!("{GATEWAY_ROOT}/v1/desktop/summary");
    let (status, body) = get_bearer("Korvexor Gateway", &url, access_token)?;
    parse_summary_response(email, status, &body)
}

pub fn create_desktop_api_key(access_token: &str, label: &str) -> Result<KeyCreateFetch, String> {
    if !is_valid_token(access_token) {
        return Ok(KeyCreateFetch::Unauthorized);
    }
    let url = format!("{GATEWAY_ROOT}/v1/key-actions");
    let payload = json!({
        "action": "CREATE",
        "label": label,
        "purpose": "BUSINESS",
    });
    let (status, body) = send_json("Korvexor Gateway", &url, Some(access_token), &payload)?;
    parse_key_create_response(status, &body)
}
