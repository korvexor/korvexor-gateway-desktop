use super::{
    ACCOUNTS_ROOT, CONSOLE_API_ROOT, AccountSession, KeyCreateFetch, OidcTokenFetch, ParsedLogin,
    ParsedRegister, RedeemFetch, RefreshFetch, ResendResponse, SubscriptionFetch, SummaryFetch,
    is_valid_token, oidc::OIDC_CLIENT_ID, parse_key_create_response, parse_login_response,
    parse_oidc_token_response, parse_redeem_response, parse_refresh_response,
    parse_register_response, parse_resend_response, parse_subscription_response,
    parse_summary_response, parse_userinfo_email, parse_verify_confirm_response,
};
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

fn send_form(
    service: &str,
    url: &str,
    params: &[(&str, &str)],
) -> Result<(u16, Vec<u8>), String> {
    let http = account_http()?;
    let encoded: String = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params.iter().copied())
        .finish();
    let response = http
        .post(url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .body(encoded)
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

const LEGAL_TERMS_VERSION: &str = "2026-12-29";

fn register_request_payload(email: &str, password: &str) -> serde_json::Value {
    json!({
        "email": email,
        "password": password,
        "termsAccepted": true,
        "termsVersion": LEGAL_TERMS_VERSION,
    })
}

pub fn register_personal(email: &str, password: &str) -> Result<ParsedRegister, String> {
    let url = format!("{ACCOUNTS_ROOT}/v1/auth/register/personal");
    let payload = register_request_payload(email, password);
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

fn login_request_payload(email: &str, password: &str) -> serde_json::Value {
    json!({
        "email": email,
        "password": password,
        "remember": true,
    })
}

pub fn login(email: &str, password: &str) -> Result<ParsedLogin, String> {
    let url = format!("{ACCOUNTS_ROOT}/v1/auth/login");
    let payload = login_request_payload(email, password);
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

pub fn exchange_oidc_code(
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<OidcTokenFetch, String> {
    let url = format!("{ACCOUNTS_ROOT}/oauth/token");
    let (status, body) = send_form(
        "Korvexor 账号服务",
        &url,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", OIDC_CLIENT_ID),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier),
        ],
    )?;
    parse_oidc_token_response(status, &body)
}

pub fn refresh_oidc(refresh_token: &str) -> Result<OidcTokenFetch, String> {
    if !is_valid_token(refresh_token) {
        return Ok(OidcTokenFetch::Unauthorized);
    }
    let url = format!("{ACCOUNTS_ROOT}/oauth/token");
    let (status, body) = send_form(
        "Korvexor 账号服务",
        &url,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", OIDC_CLIENT_ID),
            ("refresh_token", refresh_token),
        ],
    )?;
    parse_oidc_token_response(status, &body)
}

pub fn fetch_oidc_userinfo_email(access_token: &str) -> Result<Option<String>, String> {
    if !is_valid_token(access_token) {
        return Ok(None);
    }
    let url = format!("{ACCOUNTS_ROOT}/oauth/userinfo");
    let (status, body) = get_bearer("Korvexor 账号服务", &url, access_token)?;
    parse_userinfo_email(status, &body)
}

pub fn fetch_desktop_summary(email: &str, access_token: &str) -> Result<SummaryFetch, String> {
    if !is_valid_token(access_token) {
        return Ok(SummaryFetch::Unauthorized);
    }
    let url = format!("{CONSOLE_API_ROOT}/v1/desktop/summary");
    let (status, body) = get_bearer("Korvexor 控制台服务", &url, access_token)?;
    parse_summary_response(email, status, &body)
}

pub fn fetch_subscription(access_token: &str) -> Result<SubscriptionFetch, String> {
    if !is_valid_token(access_token) {
        return Ok(SubscriptionFetch::Unauthorized);
    }
    let url = format!("{CONSOLE_API_ROOT}/v1/subscription");
    let (status, body) = get_bearer("Korvexor 控制台服务", &url, access_token)?;
    parse_subscription_response(status, &body)
}

pub fn redeem_cdk(access_token: &str, code: &str) -> Result<RedeemFetch, String> {
    if !is_valid_token(access_token) {
        return Ok(RedeemFetch::Unauthorized);
    }
    let url = format!("{CONSOLE_API_ROOT}/v1/subscription/redeem");
    let payload = json!({ "code": code });
    let (status, body) = send_json("Korvexor 控制台服务", &url, Some(access_token), &payload)?;
    parse_redeem_response(status, &body)
}

pub fn create_desktop_api_key(access_token: &str, label: &str) -> Result<KeyCreateFetch, String> {
    if !is_valid_token(access_token) {
        return Ok(KeyCreateFetch::Unauthorized);
    }
    let url = format!("{CONSOLE_API_ROOT}/v1/key-actions");
    let payload = json!({
        "action": "CREATE",
        "label": label,
        "purpose": "BUSINESS",
    });
    let (status, body) = send_json("Korvexor 控制台服务", &url, Some(access_token), &payload)?;
    parse_key_create_response(status, &body)
}

/// Uploads a pre-redacted JSON diagnostic report payload to
/// `POST https://console-api.korvexor.cn/v1/desktop/diagnostics/reports`.
pub fn upload_diagnostic_report(
    bearer_token: &str,
    payload_json: &str,
) -> Result<crate::storage::DiagnosticReportUploadResult, String> {
    if !is_valid_token(bearer_token) {
        return Err("请先登录 Korvexor 账号或配置有效凭据后再上传诊断报告".into());
    }
    if payload_json.len() > 64 * 1024 {
        return Err("诊断报告体积超出 64KB 限制".into());
    }
    let http = account_http()?;
    let url = format!("{CONSOLE_API_ROOT}/v1/desktop/diagnostics/reports");
    let response = http
        .post(&url)
        .bearer_auth(bearer_token)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .body(payload_json.to_owned())
        .send()
        .map_err(|error| map_transport_error("Korvexor 诊断服务", &error))?;
    let (status, body) = read_bounded_response("Korvexor 诊断服务", response)?;
    match status {
        200 | 201 => {
            let parsed: serde_json::Value = serde_json::from_slice(&body)
                .map_err(|_| "诊断服务返回的数据格式无效".to_string())?;
            let data = parsed.get("data").unwrap_or(&parsed);
            let report_id = data
                .get("reportId")
                .or_else(|| data.get("report_id"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "诊断服务未返回有效的报告编号".to_string())?
                .to_owned();
            let expires_at = data
                .get("expiresAt")
                .or_else(|| data.get("expires_at"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            Ok(crate::storage::DiagnosticReportUploadResult {
                report_id,
                expires_at,
            })
        }
        401 | 403 => Err("登录状态已失效，请重新登录 Korvexor 账号后再上传诊断报告".into()),
        413 => Err("诊断报告体积超出服务端限制".into()),
        429 => Err("诊断报告上传过于频繁，请稍后再试".into()),
        _ => Err(format!("上传诊断报告失败（HTTP {status}），请稍后重试")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_payload_requests_persistent_remember_session() {
        let payload = login_request_payload("user@example.com", "secret-pass");
        assert_eq!(payload["email"], "user@example.com");
        assert_eq!(payload["password"], "secret-pass");
        assert_eq!(payload["remember"], true);
    }

    #[test]
    fn register_payload_includes_terms_consent() {
        let payload = register_request_payload("user@example.com", "Password123");
        assert_eq!(payload["email"], "user@example.com");
        assert_eq!(payload["password"], "Password123");
        assert_eq!(payload["termsAccepted"], true);
        assert_eq!(payload["termsVersion"], "2026-12-29");
    }
}
