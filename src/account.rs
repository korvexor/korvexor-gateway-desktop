use crate::gateway::validate_key;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;
use url::Url;

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub mod live;

pub mod oidc;
pub mod service;

pub use service::{
    AccountBackend, AccountService, AutoApplyItem, AutoApplyOutcome, MemorySessionStore,
    SandboxAccountBackend, SandboxAccountService, SessionStore, client_key_label,
};

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub use service::{KeyringSessionStore, LiveAccountBackend, LiveAccountService};

pub const ACCOUNTS_ROOT: &str = "https://accounts.korvexor.cn";
pub const CONSOLE_ROOT: &str = "https://console.korvexor.cn";
pub const CONSOLE_API_ROOT: &str = "https://console-api.korvexor.cn";
pub const WEBSITE_ROOT: &str = "https://www.korvexor.com";
pub const UPGRADE_URL: &str = "https://console.korvexor.cn/plan";
pub const REDEEM_URL: &str = "https://console.korvexor.cn/redeem";
pub const BIND_PROVIDER_URL: &str = "https://console.korvexor.cn/models";

const DEFAULT_RETRY_AFTER_SECONDS: u64 = 60;
const ALLOWED_EXTERNAL_HOSTS: &[&str] = &[
    "www.korvexor.com",
    "console.korvexor.cn",
    "accounts.korvexor.cn",
];
const ALLOWED_PURCHASE_HOST_SUFFIXES: &[&str] = &["weidian.com", "korvexor.cn", "korvexor.com"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CdkStoreItem {
    pub sku: String,
    pub title: String,
    #[serde(default)]
    pub price_label: String,
    #[serde(default)]
    pub quota_label: String,
    #[serde(default)]
    pub badge: String,
    pub url: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthOrigin {
    #[default]
    Direct,
    Oidc,
}

impl AuthOrigin {
    pub fn as_storage(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Oidc => "oidc",
        }
    }

    pub fn from_storage(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "oidc" => Self::Oidc,
            _ => Self::Direct,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct AccountSession {
    pub access_token: String,
    pub refresh_token: String,
    pub email: String,
    pub auth_origin: AuthOrigin,
}

impl fmt::Debug for AccountSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AccountSession")
            .field("email", &self.email)
            .field("auth_origin", &self.auth_origin)
            .field("access_token", &"[REDACTED]")
            .field("refresh_token", &"[REDACTED]")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountSummary {
    pub signed_in: bool,
    pub email: Option<String>,
    pub tenant_id: Option<String>,
    pub tenant_name: Option<String>,
    pub tier: Option<String>,
    pub workspace_mode: String,
    pub call_ready: bool,
    pub has_byok_credential: bool,
    pub has_gateway_api_key: bool,
    pub trial_enabled: bool,
    pub trial_provisioned: bool,
    pub trial_total_tokens: u64,
    pub trial_used_tokens: u64,
    pub trial_remaining_tokens: u64,
    pub trial_expire_at: Option<String>,
    pub trial_exhausted: bool,
    pub requests_30d: u64,
    pub saved_tokens_30d: u64,
    pub saved_pct_30d: f64,
    pub console_url: String,
    pub upgrade_url: String,
    #[serde(default = "default_redeem_url")]
    pub redeem_url: String,
    #[serde(default)]
    pub cdk_purchase_url: Option<String>,
    #[serde(default)]
    pub cdk_store_items: Vec<CdkStoreItem>,
    #[serde(default)]
    pub subscription_plan_name: Option<String>,
    #[serde(default)]
    pub subscription_ends_at: Option<String>,
    pub bind_provider_url: String,
    pub degraded: bool,
}

fn default_redeem_url() -> String {
    REDEEM_URL.into()
}

impl AccountSummary {
    pub fn signed_out() -> Self {
        Self {
            signed_in: false,
            email: None,
            tenant_id: None,
            tenant_name: None,
            tier: None,
            workspace_mode: "signed_out".into(),
            call_ready: false,
            has_byok_credential: false,
            has_gateway_api_key: false,
            trial_enabled: false,
            trial_provisioned: false,
            trial_total_tokens: 0,
            trial_used_tokens: 0,
            trial_remaining_tokens: 0,
            trial_expire_at: None,
            trial_exhausted: false,
            requests_30d: 0,
            saved_tokens_30d: 0,
            saved_pct_30d: 0.0,
            console_url: CONSOLE_ROOT.into(),
            upgrade_url: UPGRADE_URL.into(),
            redeem_url: REDEEM_URL.into(),
            cdk_purchase_url: resolve_cdk_purchase_url(None),
            cdk_store_items: Vec::new(),
            subscription_plan_name: None,
            subscription_ends_at: None,
            bind_provider_url: BIND_PROVIDER_URL.into(),
            degraded: false,
        }
    }

    pub fn basic_fallback(email: &str) -> Self {
        let trimmed = email.trim();
        Self {
            signed_in: true,
            email: (!trimmed.is_empty()).then(|| trimmed.to_owned()),
            workspace_mode: "basic".into(),
            degraded: true,
            ..Self::signed_out()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedRedeem {
    pub effect: String,
    pub duration_days: i32,
    pub current_period_end: Option<String>,
    pub plan_display_name: Option<String>,
    pub code_prefix: Option<String>,
    pub target_tier: Option<String>,
    #[serde(default)]
    pub trial_tokens_granted: Option<u64>,
    #[serde(default)]
    pub trial_grant_skipped_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RedeemOutcome {
    pub effect: String,
    pub duration_days: i32,
    pub current_period_end: Option<String>,
    pub plan_display_name: Option<String>,
    pub code_prefix: Option<String>,
    #[serde(default)]
    pub trial_tokens_granted: Option<u64>,
    #[serde(default)]
    pub trial_grant_skipped_reason: Option<String>,
    pub summary: AccountSummary,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RedeemFetch {
    Redeemed(ParsedRedeem),
    Unauthorized,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubscriptionSnapshot {
    pub plan_display_name: Option<String>,
    pub target_tier: Option<String>,
    pub ends_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubscriptionFetch {
    Ok(SubscriptionSnapshot),
    Unauthorized,
    Unavailable,
}

#[derive(Clone, PartialEq, Eq)]
pub enum OidcTokenFetch {
    Tokens {
        access_token: String,
        refresh_token: String,
    },
    Unauthorized,
}

impl fmt::Debug for OidcTokenFetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tokens { .. } => write!(f, "Tokens([REDACTED])"),
            Self::Unauthorized => write!(f, "Unauthorized"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegisterResponse {
    pub status: String,
    pub email: String,
    pub retry_after_seconds: u64,
    pub message: String,
    pub summary: Option<AccountSummary>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginResponse {
    pub status: String,
    pub email: String,
    pub retry_after_seconds: Option<u64>,
    pub web_login_url: Option<String>,
    pub message: String,
    pub summary: Option<AccountSummary>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResendResponse {
    pub email: String,
    pub retry_after_seconds: u64,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedRegister {
    Authenticated(AccountSession),
    VerifyRequired {
        email: String,
        retry_after_seconds: u64,
        message: String,
    },
    EmailExists {
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedLogin {
    Authenticated(AccountSession),
    VerifyRequired {
        email: String,
        retry_after_seconds: u64,
        message: String,
    },
    TurnstileRequired {
        web_login_url: String,
        message: String,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub enum RefreshFetch {
    Refreshed(AccountSession),
    Unauthorized,
}

impl fmt::Debug for RefreshFetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refreshed(session) => f.debug_tuple("Refreshed").field(session).finish(),
            Self::Unauthorized => write!(f, "Unauthorized"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SummaryFetch {
    Ok(AccountSummary),
    Unauthorized,
    NotFoundFallback(AccountSummary),
}

#[derive(Clone, PartialEq, Eq)]
pub enum KeyCreateFetch {
    Created(String),
    Unauthorized,
}

impl fmt::Debug for KeyCreateFetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Created(_) => f.debug_tuple("Created").field(&"[REDACTED]").finish(),
            Self::Unauthorized => write!(f, "Unauthorized"),
        }
    }
}

pub fn validate_email(raw: &str) -> Result<String, String> {
    let email = raw.trim().to_ascii_lowercase();
    if email.is_empty()
        || email.len() > 254
        || email.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("请输入有效的邮箱地址".into());
    }
    let mut parts = email.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err("请输入有效的邮箱地址".into());
    };
    if local.is_empty()
        || domain.is_empty()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err("请输入有效的邮箱地址".into());
    }
    Ok(email)
}

pub fn validate_password(raw: &str) -> Result<&str, String> {
    if raw.is_empty() {
        return Err("请输入密码".into());
    }
    let count = raw.chars().count();
    if count < 8 {
        return Err("密码长度至少为 8 位".into());
    }
    if count > 128 {
        return Err("密码长度不能超过 128 位".into());
    }
    Ok(raw)
}

pub fn validate_verify_code(raw: &str) -> Result<String, String> {
    let code = raw.trim();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err("请输入 6 位数字验证码".into());
    }
    Ok(code.to_owned())
}

/// Normalizes a pasted CDK code matching the Console `redeem-code-card.tsx` rules:
/// full-width ASCII -> half-width, ideographic space -> space, unicode dashes -> `-`, trimmed & uppercased.
pub fn normalize_cdk_code(raw: &str) -> String {
    let converted: String = raw
        .chars()
        .map(|ch| match ch {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(ch as u32 - 0xFEE0).unwrap_or(ch),
            '\u{3000}' => ' ',
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE58}' | '\u{FE63}' => '-',
            other => other,
        })
        .collect();
    converted.trim().to_ascii_uppercase()
}

pub fn validate_cdk_code(raw: &str) -> Result<String, String> {
    let code = normalize_cdk_code(raw);
    if code.is_empty() {
        return Err("请输入 CDK 兑换码".into());
    }
    if code.len() > 128 {
        return Err("兑换码长度不能超过 128 位".into());
    }
    if !code.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("兑换码格式无效，请检查是否包含空格或特殊字符".into());
    }
    Ok(code)
}

pub fn validate_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err("不允许打开该链接".into());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "链接格式无效".to_string())?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return Err("仅允许打开受信任的 Korvexor HTTPS 链接".into());
    }
    let Some(host) = parsed.host_str() else {
        return Err("仅允许打开受信任的 Korvexor HTTPS 链接".into());
    };
    if !ALLOWED_EXTERNAL_HOSTS.contains(&host) {
        return Err("仅允许打开受信任的 Korvexor 域链接".into());
    }
    Ok(parsed.into())
}

/// Extracts a CDK code (preferring `KXV-...` / `KVX-...` tokens when pasted from an order SMS
/// or store message) and normalizes it for the redeem input field.
pub fn extract_cdk_code_from_text(raw: &str) -> Option<String> {
    let normalized = normalize_cdk_code(raw);
    if normalized.is_empty() {
        return None;
    }
    for token in normalized.split(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
        let candidate = token.trim_matches('-');
        if (candidate.starts_with("KXV-") || candidate.starts_with("KVX-"))
            && candidate.len() >= 8
            && candidate.len() <= 128
        {
            return Some(candidate.to_owned());
        }
    }
    if normalized.len() <= 128 && normalized.bytes().all(|b| b.is_ascii_graphic()) {
        return Some(normalized);
    }
    None
}

fn is_allowed_purchase_host(domain: &str) -> bool {
    let lower = domain.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.starts_with('.') || lower.ends_with('.') || lower.contains("..") {
        return false;
    }
    ALLOWED_PURCHASE_HOST_SUFFIXES
        .iter()
        .any(|suffix| lower == *suffix || lower.ends_with(&format!(".{suffix}")))
}

/// Validates a CDK purchase URL against the pinned store domain allowlist
/// (`weidian.com`, `*.weidian.com`, `korvexor.cn`, `*.korvexor.cn`, `korvexor.com`, `*.korvexor.com`).
pub fn validate_purchase_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("购买链接格式无效".into());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "购买链接格式无效".to_string())?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return Err("购买链接仅支持标准 HTTPS 地址".into());
    }
    match parsed.host() {
        Some(url::Host::Domain(domain)) if is_allowed_purchase_host(domain) => Ok(parsed.into()),
        _ => Err("购买链接仅允许受信任的官方商店域名".into()),
    }
}

pub fn resolve_cdk_purchase_url(server_link: Option<&str>) -> Option<String> {
    if let Some(url) = server_link.and_then(|raw| validate_purchase_url(raw).ok()) {
        return Some(url);
    }
    // Never honor runtime env override in release builds to prevent local phishing redirection.
    if cfg!(debug_assertions)
        && let Ok(env_val) = std::env::var("KORVEXOR_CDK_PURCHASE_URL")
        && let Ok(url) = validate_purchase_url(&env_val)
    {
        return Some(url);
    }
    option_env!("KORVEXOR_CDK_PURCHASE_URL")
        .and_then(|raw| validate_purchase_url(raw).ok())
}

fn parse_cdk_store_items(links: Option<&Value>) -> Vec<CdkStoreItem> {
    let Some(items) = links.and_then(|l| {
        l.get("cdkStoreItems")
            .or_else(|| l.get("cdk_store_items"))
            .and_then(Value::as_array)
    }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in items.iter().take(12) {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let get_str = |keys: &[&str]| -> String {
            keys.iter()
                .find_map(|k| obj.get(*k).and_then(Value::as_str))
                .map(str::trim)
                .unwrap_or("")
                .to_owned()
        };
        let title = get_str(&["title"]);
        let raw_url = get_str(&["url"]);
        let Ok(url) = validate_purchase_url(&raw_url) else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        out.push(CdkStoreItem {
            sku: get_str(&["sku"]),
            title,
            price_label: get_str(&["priceLabel", "price_label"]),
            quota_label: get_str(&["quotaLabel", "quota_label"]),
            badge: get_str(&["badge"]),
            url,
        });
    }
    out
}

#[derive(Default)]
struct ErrorMeta {
    code: Option<String>,
    message: Option<String>,
    success_message: Option<String>,
    retry_after_seconds: Option<u64>,
    email_verification_required: bool,
    captcha_required: bool,
}

fn is_generic_envelope_message(msg: &str) -> bool {
    matches!(msg.trim().to_ascii_lowercase().as_str(), "success" | "ok")
}

fn unwrap_data(root: &Value) -> &Value {
    match root.get("data") {
        Some(data) if data.is_object() => data,
        _ => root,
    }
}

fn non_empty_str<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        value
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

fn string_or_number(value: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        match value.get(*key) {
            Some(Value::String(s)) => {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
            Some(Value::Number(n)) => return Some(n.to_string()),
            _ => {}
        }
    }
    None
}

fn u64_field(value: &Value, keys: &[&str]) -> Option<u64> {
    for key in keys {
        match value.get(*key) {
            Some(Value::Number(n)) => {
                if let Some(v) = n.as_u64() {
                    return Some(v);
                }
            }
            Some(Value::String(s)) => {
                if let Ok(v) = s.trim().parse::<u64>() {
                    return Some(v);
                }
            }
            _ => {}
        }
    }
    None
}

fn f64_field(value: &Value, keys: &[&str]) -> Option<f64> {
    for key in keys {
        match value.get(*key) {
            Some(Value::Number(n)) => {
                if let Some(v) = n.as_f64()
                    && v.is_finite()
                {
                    return Some(v);
                }
            }
            Some(Value::String(s)) => {
                if let Ok(v) = s.trim().parse::<f64>()
                    && v.is_finite()
                {
                    return Some(v);
                }
            }
            _ => {}
        }
    }
    None
}

fn bool_field(value: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_bool))
}

fn extract_error_meta(root: Option<&Value>) -> ErrorMeta {
    let Some(root) = root else {
        return ErrorMeta::default();
    };
    let data = root.get("data");
    let err_obj = root.get("error").filter(|v| v.is_object());

    let code = string_or_number(root, &["code", "errorCode", "error_code"])
        .or_else(|| err_obj.and_then(|e| string_or_number(e, &["code", "errorCode", "error_code"])))
        .or_else(|| {
            root.get("error")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .or_else(|| data.and_then(|d| string_or_number(d, &["code", "errorCode", "error_code"])));

    let message = non_empty_str(root, &["message", "detail"])
        .or_else(|| err_obj.and_then(|e| non_empty_str(e, &["message", "detail"])))
        .or_else(|| data.and_then(|d| non_empty_str(d, &["message", "detail"])))
        .map(str::to_owned);

    let success_message = data
        .and_then(|d| non_empty_str(d, &["message", "detail"]))
        .filter(|m| !is_generic_envelope_message(m))
        .or_else(|| {
            non_empty_str(root, &["message", "detail"]).filter(|m| !is_generic_envelope_message(m))
        })
        .map(str::to_owned);

    let retry_after_seconds = u64_field(root, &["retryAfterSeconds", "retry_after_seconds"])
        .or_else(|| data.and_then(|d| u64_field(d, &["retryAfterSeconds", "retry_after_seconds"])))
        .or_else(|| {
            err_obj.and_then(|e| u64_field(e, &["retryAfterSeconds", "retry_after_seconds"]))
        });

    let email_verification_required =
        bool_field(root, &["emailVerificationRequired", "email_verification_required"])
            .or_else(|| {
                data.and_then(|d| {
                    bool_field(d, &["emailVerificationRequired", "email_verification_required"])
                })
            })
            .or_else(|| {
                err_obj.and_then(|e| {
                    bool_field(e, &["emailVerificationRequired", "email_verification_required"])
                })
            })
            .unwrap_or(false);

    let captcha_keys = [
        "captchaRequired",
        "captcha_required",
        "turnstileRequired",
        "turnstile_required",
    ];
    let captcha_required = bool_field(root, &captcha_keys)
        .or_else(|| data.and_then(|d| bool_field(d, &captcha_keys)))
        .or_else(|| err_obj.and_then(|e| bool_field(e, &captcha_keys)))
        .unwrap_or(false);

    ErrorMeta {
        code,
        message,
        success_message,
        retry_after_seconds,
        email_verification_required,
        captcha_required,
    }
}

fn combined_error_text(meta: &ErrorMeta) -> String {
    let mut combined = String::new();
    if let Some(code) = &meta.code {
        combined.push_str(&code.to_ascii_lowercase());
        combined.push(' ');
    }
    if let Some(message) = &meta.message {
        combined.push_str(&message.to_ascii_lowercase());
    }
    combined
}

fn is_email_conflict(status: u16, meta: &ErrorMeta) -> bool {
    if status >= 500 {
        return false;
    }
    if status == 409 || meta.code.as_deref() == Some("20003") {
        return true;
    }
    let text = combined_error_text(meta);
    [
        "auth_conflict",
        "email_exists",
        "already_exists",
        "already_registered",
        "already registered",
        "already exists",
        "已注册",
        "已存在",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

fn is_turnstile_required(status: u16, meta: &ErrorMeta) -> bool {
    if status >= 500 {
        return false;
    }
    if meta.captcha_required || meta.code.as_deref() == Some("20008") {
        return true;
    }
    let text = combined_error_text(meta);
    [
        "turnstile",
        "captcha",
        "human_verification",
        "bot_check",
        "人机验证",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

fn is_verify_required(status: u16, meta: &ErrorMeta) -> bool {
    if status >= 500 {
        return false;
    }
    if meta.email_verification_required || meta.code.as_deref() == Some("20009") {
        return true;
    }
    let text = combined_error_text(meta);
    [
        "email_not_verified",
        "email_verification",
        "verify_email",
        "email is not verified",
        "not verified",
        "unverified",
        "未验证邮箱",
        "邮箱未验证",
        "验证邮箱",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

pub(crate) fn is_valid_token(token: &str) -> bool {
    !token.is_empty() && token.chars().all(|c| c.is_ascii_graphic())
}

fn resolve_auth_email(fallback_email: &str, payload: &Value) -> String {
    payload
        .get("user")
        .and_then(|user| non_empty_str(user, &["email"]))
        .or_else(|| non_empty_str(payload, &["email"]))
        .unwrap_or_else(|| fallback_email.trim())
        .to_owned()
}

fn extract_auth_session(fallback_email: &str, payload: &Value) -> Option<AccountSession> {
    let access_token = non_empty_str(payload, &["accessToken", "access_token"])
        .filter(|token| is_valid_token(token))?;
    let refresh_token = non_empty_str(payload, &["refreshToken", "refresh_token"])
        .filter(|token| is_valid_token(token))?;
    Some(AccountSession {
        access_token: access_token.to_owned(),
        refresh_token: refresh_token.to_owned(),
        email: resolve_auth_email(fallback_email, payload),
        auth_origin: AuthOrigin::Direct,
    })
}

fn retry_after_or_default(meta: &ErrorMeta) -> u64 {
    meta.retry_after_seconds
        .filter(|&seconds| seconds > 0)
        .unwrap_or(DEFAULT_RETRY_AFTER_SECONDS)
}

fn sanitize_link(raw: Option<&str>, fallback: &str) -> String {
    raw.and_then(|url| validate_external_url(url).ok())
        .unwrap_or_else(|| fallback.to_owned())
}

pub fn parse_register_response(
    email: &str,
    status: u16,
    body: &[u8],
) -> Result<ParsedRegister, String> {
    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "注册请求过于频繁，请稍后再试".into()));
    }
    if is_email_conflict(status, &meta) {
        return Ok(ParsedRegister::EmailExists {
            message: meta
                .message
                .unwrap_or_else(|| "该邮箱已注册，请直接登录".into()),
        });
    }
    if matches!(status, 200..=202) {
        let Some(root) = root else {
            return Err("注册响应格式无效".into());
        };
        let payload = unwrap_data(&root);
        if meta.email_verification_required {
            return Ok(ParsedRegister::VerifyRequired {
                email: resolve_auth_email(email, payload),
                retry_after_seconds: retry_after_or_default(&meta),
                message: meta
                    .success_message
                    .unwrap_or_else(|| "验证码已发送至邮箱，请查收并完成验证".into()),
            });
        }
        let Some(session) = extract_auth_session(email, payload) else {
            return Err("注册响应缺少有效登录凭据".into());
        };
        return Ok(ParsedRegister::Authenticated(session));
    }

    Err(meta
        .message
        .unwrap_or_else(|| format!("注册失败（HTTP {status}）")))
}

pub fn parse_verify_confirm_response(
    email: &str,
    status: u16,
    body: &[u8],
) -> Result<AccountSession, String> {
    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "验证请求过于频繁，请稍后再试".into()));
    }
    if matches!(status, 200 | 201) {
        let Some(root) = root else {
            return Err("邮箱验证响应格式无效".into());
        };
        let payload = unwrap_data(&root);
        return extract_auth_session(email, payload)
            .ok_or_else(|| "邮箱验证响应缺少有效登录凭据".into());
    }
    if matches!(status, 400 | 401 | 422) {
        return Err(meta.message.unwrap_or_else(|| "验证码无效或已过期".into()));
    }

    Err(meta
        .message
        .unwrap_or_else(|| format!("邮箱验证失败（HTTP {status}）")))
}

pub fn parse_resend_response(
    email: &str,
    status: u16,
    body: &[u8],
) -> Result<ResendResponse, String> {
    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "发送验证码过于频繁，请稍后再试".into()));
    }
    if matches!(status, 200..=202) {
        return Ok(ResendResponse {
            email: email.trim().to_owned(),
            retry_after_seconds: retry_after_or_default(&meta),
            message: meta
                .success_message
                .unwrap_or_else(|| "验证码已重新发送，请查收邮箱".into()),
        });
    }

    Err(meta
        .message
        .unwrap_or_else(|| format!("重发验证码失败（HTTP {status}）")))
}

fn login_turnstile_required(message: Option<String>) -> ParsedLogin {
    ParsedLogin::TurnstileRequired {
        web_login_url: ACCOUNTS_ROOT.into(),
        message: message.unwrap_or_else(|| "当前需要完成人机验证，请前往网页登录".into()),
    }
}

fn login_verify_required(email: String, meta: &ErrorMeta, message: Option<String>) -> ParsedLogin {
    ParsedLogin::VerifyRequired {
        email,
        retry_after_seconds: retry_after_or_default(meta),
        message: message.unwrap_or_else(|| "请先完成邮箱验证后再登录".into()),
    }
}

pub fn parse_login_response(
    email: &str,
    status: u16,
    body: &[u8],
) -> Result<ParsedLogin, String> {
    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if matches!(status, 200 | 201) {
        let Some(root) = root else {
            return Err("登录响应格式无效".into());
        };
        let payload = unwrap_data(&root);
        if meta.email_verification_required {
            return Ok(login_verify_required(
                resolve_auth_email(email, payload),
                &meta,
                meta.success_message.clone(),
            ));
        }
        if let Some(session) = extract_auth_session(email, payload) {
            return Ok(ParsedLogin::Authenticated(session));
        }
        if is_turnstile_required(status, &meta) {
            return Ok(login_turnstile_required(meta.success_message.clone()));
        }
        if is_verify_required(status, &meta) {
            return Ok(login_verify_required(
                resolve_auth_email(email, payload),
                &meta,
                meta.success_message.clone(),
            ));
        }
        return Err("登录响应缺少有效凭据".into());
    }

    if is_turnstile_required(status, &meta) {
        return Ok(login_turnstile_required(meta.message.clone()));
    }
    if is_verify_required(status, &meta) {
        let resolved_email = root
            .as_ref()
            .map(|r| resolve_auth_email(email, unwrap_data(r)))
            .unwrap_or_else(|| email.trim().to_owned());
        return Ok(login_verify_required(
            resolved_email,
            &meta,
            meta.message.clone(),
        ));
    }
    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "登录尝试过于频繁，请稍后再试".into()));
    }
    if status == 401 {
        return Err(meta.message.unwrap_or_else(|| "邮箱或密码错误".into()));
    }

    Err(meta
        .message
        .unwrap_or_else(|| format!("登录失败（HTTP {status}）")))
}

pub fn parse_refresh_response(
    email: &str,
    status: u16,
    body: &[u8],
) -> Result<RefreshFetch, String> {
    if matches!(status, 401 | 403) {
        return Ok(RefreshFetch::Unauthorized);
    }

    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "刷新登录状态过于频繁，请稍后再试".into()));
    }
    if matches!(status, 200 | 201) {
        let Some(root) = root else {
            return Err("刷新凭据响应格式无效".into());
        };
        let payload = unwrap_data(&root);
        let session = extract_auth_session(email, payload)
            .ok_or_else(|| "刷新凭据响应缺少有效令牌".to_string())?;
        return Ok(RefreshFetch::Refreshed(session));
    }

    Err(meta
        .message
        .unwrap_or_else(|| format!("刷新登录状态失败（HTTP {status}）")))
}

pub fn parse_summary_response(
    email: &str,
    status: u16,
    body: &[u8],
) -> Result<SummaryFetch, String> {
    if status == 401 {
        return Ok(SummaryFetch::Unauthorized);
    }
    if status == 404 {
        return Ok(SummaryFetch::NotFoundFallback(
            AccountSummary::basic_fallback(email),
        ));
    }

    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "获取账号状态过于频繁，请稍后再试".into()));
    }
    if status != 200 {
        return Err(meta
            .message
            .unwrap_or_else(|| format!("获取账号状态失败（HTTP {status}）")));
    }

    let Some(root) = root else {
        return Err("账号摘要响应格式无效".into());
    };
    let data = match root.get("data") {
        Some(value) if value.is_object() => value,
        Some(_) => return Err("账号摘要响应格式无效".into()),
        None if root.is_object()
            && ["account", "workspace", "trial", "metrics30d", "metrics_30d", "links"]
                .iter()
                .any(|key| root.get(*key).is_some()) =>
        {
            &root
        }
        None => return Err("账号摘要响应格式无效".into()),
    };

    let account = data.get("account");
    let workspace = data.get("workspace");
    let trial = data.get("trial");
    let metrics = data
        .get("metrics30d")
        .filter(|v| v.is_object())
        .or_else(|| data.get("metrics_30d").filter(|v| v.is_object()));
    let links = data.get("links");

    let resolved_email = account
        .and_then(|a| non_empty_str(a, &["email"]))
        .map(str::to_owned)
        .or_else(|| {
            let trimmed = email.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });

    let summary = AccountSummary {
        signed_in: true,
        email: resolved_email,
        tenant_id: account.and_then(|a| string_or_number(a, &["tenantId", "tenant_id"])),
        tenant_name: account
            .and_then(|a| non_empty_str(a, &["tenantName", "tenant_name"]))
            .map(str::to_owned),
        tier: account
            .and_then(|a| non_empty_str(a, &["tier"]))
            .map(str::to_owned),
        workspace_mode: workspace
            .and_then(|w| non_empty_str(w, &["mode"]))
            .unwrap_or("basic")
            .to_owned(),
        call_ready: workspace
            .and_then(|w| bool_field(w, &["callReady", "call_ready"]))
            .unwrap_or(false),
        has_byok_credential: workspace
            .and_then(|w| bool_field(w, &["hasByokCredential", "has_byok_credential"]))
            .unwrap_or(false),
        has_gateway_api_key: workspace
            .and_then(|w| bool_field(w, &["hasGatewayApiKey", "has_gateway_api_key"]))
            .unwrap_or(false),
        trial_enabled: trial
            .and_then(|t| bool_field(t, &["enabled"]))
            .unwrap_or(false),
        trial_provisioned: trial
            .and_then(|t| bool_field(t, &["provisioned"]))
            .unwrap_or(false),
        trial_total_tokens: trial
            .and_then(|t| u64_field(t, &["totalTokens", "total_tokens"]))
            .unwrap_or(0),
        trial_used_tokens: trial
            .and_then(|t| u64_field(t, &["usedTokens", "used_tokens"]))
            .unwrap_or(0),
        trial_remaining_tokens: trial
            .and_then(|t| u64_field(t, &["remainingTokens", "remaining_tokens"]))
            .unwrap_or(0),
        trial_expire_at: trial.and_then(|t| string_or_number(t, &["expireAt", "expire_at"])),
        trial_exhausted: trial
            .and_then(|t| bool_field(t, &["exhausted"]))
            .unwrap_or(false),
        requests_30d: metrics
            .and_then(|m| u64_field(m, &["requests"]))
            .unwrap_or(0),
        saved_tokens_30d: metrics
            .and_then(|m| u64_field(m, &["savedTokens", "saved_tokens"]))
            .unwrap_or(0),
        saved_pct_30d: metrics
            .and_then(|m| f64_field(m, &["savedPct", "saved_pct"]))
            .unwrap_or(0.0),
        console_url: sanitize_link(
            links.and_then(|l| non_empty_str(l, &["consoleUrl", "console_url"])),
            CONSOLE_ROOT,
        ),
        upgrade_url: sanitize_link(
            links.and_then(|l| non_empty_str(l, &["upgradeUrl", "upgrade_url"])),
            UPGRADE_URL,
        ),
        redeem_url: sanitize_link(
            links.and_then(|l| non_empty_str(l, &["redeemUrl", "redeem_url"])),
            REDEEM_URL,
        ),
        cdk_purchase_url: resolve_cdk_purchase_url(
            links.and_then(|l| non_empty_str(l, &["cdkPurchaseUrl", "cdk_purchase_url"])),
        ),
        cdk_store_items: parse_cdk_store_items(links),
        subscription_plan_name: None,
        subscription_ends_at: None,
        bind_provider_url: sanitize_link(
            links.and_then(|l| non_empty_str(l, &["bindProviderUrl", "bind_provider_url"])),
            BIND_PROVIDER_URL,
        ),
        degraded: false,
    };

    Ok(SummaryFetch::Ok(summary))
}

pub fn parse_redeem_response(status: u16, body: &[u8]) -> Result<RedeemFetch, String> {
    if status == 401 {
        return Ok(RedeemFetch::Unauthorized);
    }
    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if status == 403 {
        return Err(
            "当前账号无权在该工作区兑换套餐（需要工作区管理员权限），请联系管理员或切换个人工作区"
                .into(),
        );
    }
    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "兑换请求过于频繁，请稍后再试".into()));
    }
    if matches!(status, 200 | 201) {
        let Some(root) = root else {
            return Err("CDK 兑换响应格式无效".into());
        };
        let data = unwrap_data(&root);
        let redeem = data.get("redeem").filter(|v| v.is_object()).unwrap_or(data);
        let subscription = data.get("subscription").filter(|v| v.is_object());
        let effect = non_empty_str(redeem, &["effect"])
            .unwrap_or("ACTIVATED")
            .to_owned();
        let duration_days = u64_field(redeem, &["durationDays", "duration_days"])
            .unwrap_or(0)
            .min(i32::MAX as u64) as i32;
        let current_period_end = non_empty_str(
            redeem,
            &["currentPeriodEnd", "current_period_end"],
        )
        .or_else(|| {
            subscription
                .and_then(|s| s.get("active"))
                .and_then(|a| non_empty_str(a, &["endsAt", "ends_at"]))
        })
        .map(str::to_owned);
        let plan_display_name =
            non_empty_str(redeem, &["planDisplayName", "plan_display_name"]).map(str::to_owned);
        let code_prefix =
            non_empty_str(redeem, &["codePrefix", "code_prefix"]).map(str::to_owned);
        let target_tier = subscription
            .and_then(|s| s.get("entitlements"))
            .and_then(|e| non_empty_str(e, &["targetTier", "target_tier"]))
            .map(str::to_owned);
        let trial_tokens_granted = u64_field(
            redeem,
            &["trialTokensGranted", "trial_tokens_granted"],
        )
        .or_else(|| u64_field(data, &["trialTokensGranted", "trial_tokens_granted"]));
        let trial_grant_skipped_reason = non_empty_str(
            redeem,
            &["trialGrantSkippedReason", "trial_grant_skipped_reason"],
        )
        .or_else(|| {
            non_empty_str(
                data,
                &["trialGrantSkippedReason", "trial_grant_skipped_reason"],
            )
        })
        .map(str::to_owned);
        return Ok(RedeemFetch::Redeemed(ParsedRedeem {
            effect,
            duration_days,
            current_period_end,
            plan_display_name,
            code_prefix,
            target_tier,
            trial_tokens_granted,
            trial_grant_skipped_reason,
        }));
    }

    Err(meta
        .message
        .unwrap_or_else(|| format!("CDK 兑换失败（HTTP {status}）")))
}

pub fn parse_subscription_response(status: u16, body: &[u8]) -> Result<SubscriptionFetch, String> {
    if status == 401 {
        return Ok(SubscriptionFetch::Unauthorized);
    }
    if matches!(status, 403 | 404) {
        return Ok(SubscriptionFetch::Unavailable);
    }
    if status != 200 {
        return Ok(SubscriptionFetch::Unavailable);
    }
    let Ok(root) = serde_json::from_slice::<Value>(body) else {
        return Ok(SubscriptionFetch::Unavailable);
    };
    let data = unwrap_data(&root);
    let active = data.get("active").filter(|v| v.is_object());
    let entitlements = data.get("entitlements").filter(|v| v.is_object());
    let target_tier = entitlements
        .and_then(|e| non_empty_str(e, &["targetTier", "target_tier"]))
        .map(str::to_owned);
    let plan_display_name = active
        .and_then(|a| non_empty_str(a, &["displayName", "display_name", "skuCode", "sku_code"]))
        .map(str::to_owned);
    let ends_at = active
        .and_then(|a| non_empty_str(a, &["endsAt", "ends_at"]))
        .map(str::to_owned);
    Ok(SubscriptionFetch::Ok(SubscriptionSnapshot {
        plan_display_name,
        target_tier,
        ends_at,
    }))
}

pub fn parse_oidc_token_response(status: u16, body: &[u8]) -> Result<OidcTokenFetch, String> {
    if matches!(status, 401 | 403) {
        return Ok(OidcTokenFetch::Unauthorized);
    }
    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());
    if status == 400
        && meta
            .code
            .as_deref()
            .is_some_and(|c| c.eq_ignore_ascii_case("invalid_grant"))
    {
        return Ok(OidcTokenFetch::Unauthorized);
    }
    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "浏览器登录交换令牌过于频繁，请稍后再试".into()));
    }
    if matches!(status, 200 | 201) {
        let Some(root) = root else {
            return Err("OIDC 令牌响应格式无效".into());
        };
        let payload = unwrap_data(&root);
        let access_token = non_empty_str(payload, &["access_token", "accessToken"])
            .filter(|t| is_valid_token(t))
            .ok_or_else(|| "OIDC 响应缺少有效 access_token".to_string())?;
        let refresh_token = non_empty_str(payload, &["refresh_token", "refreshToken"])
            .filter(|t| is_valid_token(t))
            .ok_or_else(|| "OIDC 响应缺少有效 refresh_token".to_string())?;
        return Ok(OidcTokenFetch::Tokens {
            access_token: access_token.to_owned(),
            refresh_token: refresh_token.to_owned(),
        });
    }
    Err(meta
        .message
        .unwrap_or_else(|| format!("浏览器登录交换令牌失败（HTTP {status}）")))
}

pub fn parse_userinfo_email(status: u16, body: &[u8]) -> Result<Option<String>, String> {
    if status != 200 {
        return Ok(None);
    }
    let Ok(root) = serde_json::from_slice::<Value>(body) else {
        return Ok(None);
    };
    let payload = unwrap_data(&root);
    Ok(non_empty_str(payload, &["email"]).map(str::to_owned))
}

pub fn format_redeem_warning(skipped_reason: Option<&str>) -> Option<String> {
    let reason = skipped_reason?.trim();
    if reason.is_empty() {
        return None;
    }
    if reason.eq_ignore_ascii_case("TRIAL_CDK_GRANT_LIMIT_REACHED") {
        Some("提示：该账号已领取过体验卡托管额度，本次兑换未重复发放体验 Token（套餐时长已正常生效）。".into())
    } else {
        Some(format!("提示：本次兑换未额外发放体验托管额度（{reason}）。"))
    }
}

pub fn format_redeem_message(redeem: &ParsedRedeem) -> String {
    let plan = redeem
        .plan_display_name
        .as_deref()
        .or(redeem.target_tier.as_deref())
        .unwrap_or("已升级套餐");
    let verb = match redeem.effect.trim().to_ascii_uppercase().as_str() {
        "EXTENDED" => "已续期",
        "UPGRADED" | "UPGRADE" => "已升级",
        _ => "已激活",
    };
    let mut parts = vec![format!("CDK {verb}：{plan}")];
    if let Some(tokens) = redeem.trial_tokens_granted.filter(|&t| t > 0) {
        parts.push(format!("已发放 {tokens} Token 托管额度"));
    }
    if redeem.duration_days > 0 {
        parts.push(format!("有效期 +{} 天", redeem.duration_days));
    }
    if let Some(end) = redeem.current_period_end.as_deref()
        && !end.trim().is_empty()
    {
        parts.push(format!("到期时间 {}", end.trim()));
    }
    parts.join(" · ")
}

pub fn parse_key_create_response(status: u16, body: &[u8]) -> Result<KeyCreateFetch, String> {
    if status == 401 {
        return Ok(KeyCreateFetch::Unauthorized);
    }

    let root = serde_json::from_slice::<Value>(body).ok();
    let meta = extract_error_meta(root.as_ref());

    if status == 429 {
        return Err(meta
            .message
            .unwrap_or_else(|| "创建 API Key 过于频繁，请稍后再试".into()));
    }
    if matches!(status, 200 | 201) {
        let Some(root) = root else {
            return Err("创建 API Key 响应格式无效".into());
        };
        let payload = unwrap_data(&root);
        let Some(secret) = non_empty_str(payload, &["secret", "apiKey", "key", "api_key"]) else {
            return Err("Gateway 未返回有效的 API Key".into());
        };
        validate_key(secret).map_err(|_| "Gateway 返回了无效的 API Key".to_string())?;
        return Ok(KeyCreateFetch::Created(secret.to_owned()));
    }

    Err(meta
        .message
        .unwrap_or_else(|| format!("创建 Gateway API Key 失败（HTTP {status}）")))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Group 1: Input validation
    #[test]
    fn validates_and_normalizes_emails() {
        assert_eq!(
            validate_email("  Alice+Test@Example.COM  ").unwrap(),
            "alice+test@example.com"
        );
        assert_eq!(validate_email("a@b.co").unwrap(), "a@b.co");

        for invalid in [
            "",
            "   ",
            "not-an-email",
            "@example.com",
            "alice@",
            "alice@localhost",
            "alice@.example.com",
            "alice@example.com.",
            "alice@example..com",
            "a@b@example.com",
            "alice smith@example.com",
            "alice\n@example.com",
            "alice\t@example.com",
        ] {
            assert!(
                validate_email(invalid).is_err(),
                "expected invalid email: {invalid:?}"
            );
        }
    }

    #[test]
    fn validates_passwords_without_rejecting_leading_or_trailing_spaces() {
        assert_eq!(validate_password("12345678").unwrap(), "12345678");
        assert_eq!(validate_password("  pass1234  ").unwrap(), "  pass1234  ");
        let max_len = "a".repeat(128);
        assert_eq!(validate_password(&max_len).unwrap(), max_len.as_str());

        assert!(validate_password("").is_err());
        assert!(validate_password("1234567").is_err());
        assert!(validate_password(&"a".repeat(129)).is_err());
    }

    #[test]
    fn validates_six_digit_verify_codes() {
        assert_eq!(validate_verify_code("123456").unwrap(), "123456");
        assert_eq!(validate_verify_code("  004299 \n").unwrap(), "004299");

        for invalid in ["", "12345", "1234567", "12345a", "12 3456", "١٢٣٤٥٦"] {
            assert!(
                validate_verify_code(invalid).is_err(),
                "expected invalid verify code: {invalid:?}"
            );
        }
    }

    // Group 2: External URL whitelist
    #[test]
    fn validates_whitelisted_external_urls_and_rejects_unsafe_ones() {
        assert_eq!(
            validate_external_url("https://www.korvexor.com/pricing").unwrap(),
            "https://www.korvexor.com/pricing"
        );
        assert_eq!(
            validate_external_url("https://console.korvexor.cn/billing?from=desktop#pro").unwrap(),
            "https://console.korvexor.cn/billing?from=desktop#pro"
        );
        assert_eq!(
            validate_external_url("https://accounts.korvexor.cn/login").unwrap(),
            "https://accounts.korvexor.cn/login"
        );

        for rejected in [
            "",
            "http://console.korvexor.cn/billing",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://evil.com/billing",
            "https://console.korvexor.cn.evil.com/billing",
            "https://sub.console.korvexor.cn/billing",
            "https://user@console.korvexor.cn/billing",
            "https://user:pass@console.korvexor.cn/billing",
            "https://console.korvexor.cn@evil.com/billing",
            "https://console.korvexor.cn:8443/billing",
            "https://console.korvexor.cn/billing\nmalicious",
        ] {
            assert!(
                validate_external_url(rejected).is_err(),
                "expected rejected URL: {rejected:?}"
            );
        }
    }

    // Group 3: Register response parsing
    #[test]
    fn parses_register_responses_for_flat_enveloped_verify_conflict_and_rate_limit() {
        let flat_auth = br#"{
            "accessToken": "acc_flat_1",
            "refreshToken": "ref_flat_1",
            "emailVerificationRequired": false,
            "user": { "email": "alice@example.com" },
            "tenant": { "id": "t_1", "name": "Personal" }
        }"#;
        assert_eq!(
            parse_register_response("fallback@example.com", 201, flat_auth).unwrap(),
            ParsedRegister::Authenticated(AccountSession {
                access_token: "acc_flat_1".into(),
                refresh_token: "ref_flat_1".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            })
        );

        let enveloped_verify = br#"{
            "code": "OK",
            "message": "Verification code sent",
            "data": {
                "emailVerificationRequired": true,
                "retryAfterSeconds": 45,
                "user": { "email": "bob@example.com" }
            }
        }"#;
        assert_eq!(
            parse_register_response("bob@example.com", 200, enveloped_verify).unwrap(),
            ParsedRegister::VerifyRequired {
                email: "bob@example.com".into(),
                retry_after_seconds: 45,
                message: "Verification code sent".into(),
            }
        );

        let verify_default_retry = br#"{"emailVerificationRequired": true}"#;
        assert!(matches!(
            parse_register_response("carol@example.com", 200, verify_default_retry).unwrap(),
            ParsedRegister::VerifyRequired {
                ref email,
                retry_after_seconds: 60,
                ..
            } if email == "carol@example.com"
        ));

        let conflict_status = r#"{"code":"AUTH_CONFLICT","message":"该邮箱已注册"}"#.as_bytes();
        assert!(matches!(
            parse_register_response("alice@example.com", 409, conflict_status).unwrap(),
            ParsedRegister::EmailExists { .. }
        ));

        let conflict_body = br#"{"code":"AUTH_CONFLICT","message":"Email already registered"}"#;
        assert!(matches!(
            parse_register_response("alice@example.com", 400, conflict_body).unwrap(),
            ParsedRegister::EmailExists { .. }
        ));

        let conflict_zh = r#"{"message":"账号已注册，请直接登录"}"#.as_bytes();
        assert!(matches!(
            parse_register_response("alice@example.com", 422, conflict_zh).unwrap(),
            ParsedRegister::EmailExists { .. }
        ));

        let conflict_numeric = br#"{"code":20003,"message":"Email already exists"}"#;
        assert!(matches!(
            parse_register_response("alice@example.com", 409, conflict_numeric).unwrap(),
            ParsedRegister::EmailExists { .. }
        ));

        let conflict_numeric_400 = br#"{"code":20003,"message":"conflict"}"#;
        assert!(matches!(
            parse_register_response("alice@example.com", 400, conflict_numeric_400).unwrap(),
            ParsedRegister::EmailExists { .. }
        ));

        let generic_success_verify = br#"{
            "code": 0,
            "message": "success",
            "data": {
                "emailVerificationRequired": true,
                "retryAfterSeconds": 60,
                "user": { "email": "dave@example.com" }
            }
        }"#;
        let ParsedRegister::VerifyRequired {
            email: dave_email,
            retry_after_seconds: dave_retry,
            message: dave_msg,
        } = parse_register_response("dave@example.com", 200, generic_success_verify).unwrap()
        else {
            panic!("expected VerifyRequired for generic success envelope");
        };
        assert_eq!(dave_email, "dave@example.com");
        assert_eq!(dave_retry, 60);
        assert_ne!(dave_msg.to_ascii_lowercase(), "success");

        let data_message_verify = r#"{
            "code": 0,
            "message": "success",
            "data": {
                "emailVerificationRequired": true,
                "message": "请查收注册验证码",
                "retryAfterSeconds": 45
            }
        }"#
        .as_bytes();
        let ParsedRegister::VerifyRequired {
            message: custom_msg,
            ..
        } = parse_register_response("dave@example.com", 200, data_message_verify).unwrap()
        else {
            panic!("expected VerifyRequired");
        };
        assert_eq!(custom_msg, "请查收注册验证码");

        let rate_limited = parse_register_response(
            "alice@example.com",
            429,
            br#"{"message":"too many requests"}"#,
        );
        assert!(rate_limited.is_err());

        assert!(parse_register_response("alice@example.com", 200, br#"{}"#).is_err());
        assert!(
            parse_register_response(
                "alice@example.com",
                500,
                br#"{"message":"upstream already registered"}"#
            )
            .is_err()
        );
        assert!(
            parse_register_response(
                "alice@example.com",
                200,
                br#"{"accessToken":"bad token\r\n","refreshToken":"ref_ok"}"#
            )
            .is_err()
        );
    }

    // Group 4: Verify confirm, resend & refresh parsing
    #[test]
    fn parses_verify_confirm_resend_and_refresh_responses() {
        let confirm_enveloped = br#"{
            "code": 0,
            "data": {
                "accessToken": "acc_v1",
                "refreshToken": "ref_v1",
                "user": { "email": "verified@example.com" }
            }
        }"#;
        assert_eq!(
            parse_verify_confirm_response("fallback@example.com", 200, confirm_enveloped).unwrap(),
            AccountSession {
                access_token: "acc_v1".into(),
                refresh_token: "ref_v1".into(),
                email: "verified@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            }
        );

        let confirm_flat = br#"{"accessToken":"acc_v2","refreshToken":"ref_v2"}"#;
        assert_eq!(
            parse_verify_confirm_response("fallback@example.com", 200, confirm_flat).unwrap(),
            AccountSession {
                access_token: "acc_v2".into(),
                refresh_token: "ref_v2".into(),
                email: "fallback@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            }
        );

        assert!(
            parse_verify_confirm_response("a@b.com", 400, r#"{"message":"验证码错误"}"#.as_bytes())
                .is_err()
        );

        let resend_default = parse_resend_response("alice@example.com", 200, br#"{}"#).unwrap();
        assert_eq!(resend_default.email, "alice@example.com");
        assert_eq!(resend_default.retry_after_seconds, 60);

        let resend_custom = parse_resend_response(
            "alice@example.com",
            200,
            r#"{"data":{"retryAfterSeconds":90},"message":"已发送"}"#.as_bytes(),
        )
        .unwrap();
        assert_eq!(resend_custom.retry_after_seconds, 90);
        assert_eq!(resend_custom.message, "已发送");

        let resend_generic_success = parse_resend_response(
            "alice@example.com",
            200,
            br#"{"code":0,"message":"success","data":{"retryAfterSeconds":75}}"#,
        )
        .unwrap();
        assert_eq!(resend_generic_success.retry_after_seconds, 75);
        assert_ne!(
            resend_generic_success.message.to_ascii_lowercase(),
            "success"
        );

        assert!(parse_resend_response("alice@example.com", 429, br#"{}"#).is_err());

        let refresh_ok = br#"{"accessToken":"acc_new","refreshToken":"ref_new"}"#;
        let refreshed = parse_refresh_response("alice@example.com", 200, refresh_ok).unwrap();
        assert_eq!(
            refreshed,
            RefreshFetch::Refreshed(AccountSession {
                access_token: "acc_new".into(),
                refresh_token: "ref_new".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            })
        );
        let refreshed_debug = format!("{refreshed:?}");
        assert!(!refreshed_debug.contains("acc_new"));
        assert!(!refreshed_debug.contains("ref_new"));
        assert!(refreshed_debug.contains("[REDACTED]"));

        let refresh_enveloped =
            br#"{"data":{"accessToken":"acc_env","refreshToken":"ref_env"}}"#;
        assert_eq!(
            parse_refresh_response("alice@example.com", 200, refresh_enveloped).unwrap(),
            RefreshFetch::Refreshed(AccountSession {
                access_token: "acc_env".into(),
                refresh_token: "ref_env".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            })
        );

        assert_eq!(
            parse_refresh_response("alice@example.com", 401, br#"{}"#).unwrap(),
            RefreshFetch::Unauthorized
        );
        assert_eq!(
            parse_refresh_response("alice@example.com", 403, br#"{}"#).unwrap(),
            RefreshFetch::Unauthorized
        );
        assert!(parse_refresh_response("alice@example.com", 429, br#"{}"#).is_err());
        assert!(parse_refresh_response("alice@example.com", 502, br#"{}"#).is_err());
        assert!(
            parse_refresh_response("alice@example.com", 200, br#"{"accessToken":"only_one"}"#)
                .is_err()
        );
        assert!(
            parse_refresh_response(
                "alice@example.com",
                200,
                br#"{"accessToken":"acc_ok","refreshToken":"bad refresh\n"}"#
            )
            .is_err()
        );
    }

    // Group 5: Login response parsing
    #[test]
    fn parses_login_responses_including_turnstile_and_verify_required() {
        let ok_body = br#"{
            "data": {
                "accessToken": "acc_login",
                "refreshToken": "ref_login",
                "user": { "email": "alice@example.com" }
            }
        }"#;
        assert_eq!(
            parse_login_response("alice@example.com", 200, ok_body).unwrap(),
            ParsedLogin::Authenticated(AccountSession {
                access_token: "acc_login".into(),
                refresh_token: "ref_login".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            })
        );

        for (status, body) in [
            (
                403,
                br#"{"code":"TURNSTILE_REQUIRED","message":"Please complete Turnstile"}"#.as_slice(),
            ),
            (
                400,
                br#"{"error":"captcha_required","message":"CAPTCHA check needed"}"#.as_slice(),
            ),
            (
                403,
                br#"{"code":"HUMAN_VERIFICATION","message":"Human verification required"}"#
                    .as_slice(),
            ),
            (
                403,
                br#"{"code":"BOT_CHECK_FAILED","message":"Blocked by bot_check"}"#.as_slice(),
            ),
            (
                400,
                br#"{"code":20008,"message":"Captcha invalid"}"#.as_slice(),
            ),
            (
                401,
                br#"{"code":20001,"message":"Invalid credentials","data":{"captchaRequired":true}}"#
                    .as_slice(),
            ),
            (
                403,
                br#"{"code":20001,"message":"Blocked","data":{"turnstileRequired":true}}"#
                    .as_slice(),
            ),
        ] {
            let parsed = parse_login_response("alice@example.com", status, body).unwrap();
            assert!(
                matches!(
                    parsed,
                    ParsedLogin::TurnstileRequired { ref web_login_url, .. }
                        if web_login_url == ACCOUNTS_ROOT
                ),
                "expected TurnstileRequired, got {parsed:?}"
            );
        }

        let verify_on_403 = r#"{
            "code": "EMAIL_NOT_VERIFIED",
            "message": "请先验证邮箱",
            "data": { "retryAfterSeconds": 30 }
        }"#
        .as_bytes();
        assert_eq!(
            parse_login_response("alice@example.com", 403, verify_on_403).unwrap(),
            ParsedLogin::VerifyRequired {
                email: "alice@example.com".into(),
                retry_after_seconds: 30,
                message: "请先验证邮箱".into(),
            }
        );

        let verify_numeric_20009 = br#"{
            "code": 20009,
            "message": "Email is not verified",
            "data": { "retryAfterSeconds": 55 }
        }"#;
        assert_eq!(
            parse_login_response("alice@example.com", 403, verify_numeric_20009).unwrap(),
            ParsedLogin::VerifyRequired {
                email: "alice@example.com".into(),
                retry_after_seconds: 55,
                message: "Email is not verified".into(),
            }
        );

        let verify_on_200 = br#"{
            "code": 0,
            "message": "success",
            "data": {
                "emailVerificationRequired": true,
                "user": { "email": "alice@example.com" }
            }
        }"#;
        let ParsedLogin::VerifyRequired {
            retry_after_seconds,
            message,
            ..
        } = parse_login_response("alice@example.com", 200, verify_on_200).unwrap()
        else {
            panic!("expected VerifyRequired on 200");
        };
        assert_eq!(retry_after_seconds, 60);
        assert_ne!(message.to_ascii_lowercase(), "success");

        assert!(
            parse_login_response(
                "alice@example.com",
                401,
                r#"{"message":"密码错误"}"#.as_bytes(),
            )
            .is_err()
        );
        assert!(parse_login_response("alice@example.com", 429, br#"{}"#).is_err());
        assert!(
            parse_login_response(
                "alice@example.com",
                502,
                br#"{"message":"captcha gateway 502"}"#
            )
            .is_err()
        );
        assert!(
            parse_login_response(
                "alice@example.com",
                500,
                br#"{"message":"email is not verified upstream error"}"#
            )
            .is_err()
        );
    }

    // Group 6: Desktop summary parsing
    #[test]
    fn parses_desktop_summary_sanitizes_links_and_handles_fallbacks() {
        let summary_json = br#"{
            "code": 0,
            "message": "ok",
            "data": {
                "account": {
                    "email": "",
                    "tenantId": "ten_123",
                    "tenantName": "Personal Workspace",
                    "tier": "pro"
                },
                "workspace": {
                    "mode": "trial",
                    "callReady": true,
                    "hasByokCredential": false,
                    "hasGatewayApiKey": true
                },
                "trial": {
                    "enabled": true,
                    "provisioned": true,
                    "totalTokens": 1000000,
                    "usedTokens": 250000,
                    "remainingTokens": 750000,
                    "expireAt": "2027-01-01T00:00:00Z",
                    "exhausted": false
                },
                "metrics30d": {
                    "requests": 42,
                    "savedTokens": 120000,
                    "savedPct": 31.5
                },
                "links": {
                    "consoleUrl": "https://console.korvexor.cn/overview",
                    "upgradeUrl": "https://evil.example.com/phish",
                    "bindProviderUrl": "http://console.korvexor.cn/providers"
                }
            }
        }"#;

        let fetched = parse_summary_response("session@example.com", 200, summary_json).unwrap();
        let SummaryFetch::Ok(summary) = fetched else {
            panic!("expected SummaryFetch::Ok, got {fetched:?}");
        };
        assert!(summary.signed_in);
        assert_eq!(summary.email.as_deref(), Some("session@example.com"));
        assert_eq!(summary.tenant_id.as_deref(), Some("ten_123"));
        assert_eq!(summary.tenant_name.as_deref(), Some("Personal Workspace"));
        assert_eq!(summary.tier.as_deref(), Some("pro"));
        assert_eq!(summary.workspace_mode, "trial");
        assert!(summary.call_ready);
        assert!(!summary.has_byok_credential);
        assert!(summary.has_gateway_api_key);
        assert!(summary.trial_enabled);
        assert!(summary.trial_provisioned);
        assert_eq!(summary.trial_total_tokens, 1_000_000);
        assert_eq!(summary.trial_used_tokens, 250_000);
        assert_eq!(summary.trial_remaining_tokens, 750_000);
        assert_eq!(
            summary.trial_expire_at.as_deref(),
            Some("2027-01-01T00:00:00Z")
        );
        assert!(!summary.trial_exhausted);
        assert_eq!(summary.requests_30d, 42);
        assert_eq!(summary.saved_tokens_30d, 120_000);
        assert!((summary.saved_pct_30d - 31.5).abs() < f64::EPSILON);
        assert_eq!(summary.console_url, "https://console.korvexor.cn/overview");
        assert_eq!(summary.upgrade_url, UPGRADE_URL);
        assert_eq!(summary.bind_provider_url, BIND_PROVIDER_URL);
        assert!(!summary.degraded);

        let with_gw_email = br#"{
            "code": 0,
            "data": {
                "account": { "email": "gw@example.com" },
                "workspace": { "mode": "setup_required", "callReady": false },
                "trial": {
                    "enabled": true,
                    "provisioned": true,
                    "totalTokens": 500000,
                    "usedTokens": 500000,
                    "remainingTokens": 0,
                    "exhausted": true
                },
                "metrics30d": null,
                "metrics_30d": {
                    "requests": 9,
                    "saved_tokens": 3000,
                    "saved_pct": "NaN"
                }
            }
        }"#;
        let SummaryFetch::Ok(gw_summary) =
            parse_summary_response("session@example.com", 200, with_gw_email).unwrap()
        else {
            panic!("expected SummaryFetch::Ok");
        };
        assert!(gw_summary.signed_in);
        assert_eq!(gw_summary.email.as_deref(), Some("gw@example.com"));
        assert_eq!(gw_summary.tier, None);
        assert_eq!(gw_summary.workspace_mode, "setup_required");
        assert!(!gw_summary.call_ready);
        assert!(gw_summary.trial_exhausted);
        assert_eq!(gw_summary.trial_remaining_tokens, 0);
        assert_eq!(gw_summary.requests_30d, 9);
        assert_eq!(gw_summary.saved_tokens_30d, 3000);
        assert_eq!(gw_summary.saved_pct_30d, 0.0);
        assert_eq!(gw_summary.console_url, CONSOLE_ROOT);

        assert_eq!(
            parse_summary_response("session@example.com", 401, b"").unwrap(),
            SummaryFetch::Unauthorized
        );

        let not_found = parse_summary_response("session@example.com", 404, b"").unwrap();
        let SummaryFetch::NotFoundFallback(fallback) = not_found else {
            panic!("expected NotFoundFallback, got {not_found:?}");
        };
        assert!(fallback.signed_in);
        assert_eq!(fallback.email.as_deref(), Some("session@example.com"));
        assert_eq!(fallback.tier, None);
        assert_eq!(fallback.workspace_mode, "basic");
        assert!(fallback.degraded);
        assert_eq!(fallback.console_url, CONSOLE_ROOT);
        assert_eq!(fallback.upgrade_url, UPGRADE_URL);
        assert_eq!(fallback.bind_provider_url, BIND_PROVIDER_URL);

        let blank_fallback = AccountSummary::basic_fallback("   ");
        assert!(blank_fallback.signed_in);
        assert_eq!(blank_fallback.email, None);
        assert_eq!(blank_fallback.workspace_mode, "basic");
        assert!(blank_fallback.degraded);

        let signed_out = AccountSummary::signed_out();
        assert!(!signed_out.signed_in);
        assert_eq!(signed_out.email, None);
        assert_eq!(signed_out.tenant_id, None);
        assert_eq!(signed_out.tenant_name, None);
        assert_eq!(signed_out.tier, None);
        assert_eq!(signed_out.workspace_mode, "signed_out");
        assert!(!signed_out.degraded);
        assert_eq!(signed_out.console_url, CONSOLE_ROOT);
        assert_eq!(signed_out.upgrade_url, UPGRADE_URL);
        assert_eq!(signed_out.bind_provider_url, BIND_PROVIDER_URL);

        let reg_dto = RegisterResponse {
            status: "verify_required".into(),
            email: "alice@example.com".into(),
            retry_after_seconds: 60,
            message: "已发送".into(),
            summary: None,
        };
        let reg_json = serde_json::to_value(&reg_dto).unwrap();
        assert_eq!(reg_json["status"], "verify_required");
        assert_eq!(reg_json["retry_after_seconds"], 60);

        let login_dto = LoginResponse {
            status: "authenticated".into(),
            email: "alice@example.com".into(),
            retry_after_seconds: None,
            web_login_url: None,
            message: "ok".into(),
            summary: Some(signed_out),
        };
        let login_json = serde_json::to_value(&login_dto).unwrap();
        assert_eq!(login_json["status"], "authenticated");

        assert!(parse_summary_response("session@example.com", 200, br#"{"code":0,"data":null}"#).is_err());
        assert!(parse_summary_response("session@example.com", 500, b"error").is_err());
    }

    // Group 7: Key create parsing & secret redaction
    #[test]
    fn parses_key_create_responses_and_redacts_secrets_in_debug() {
        for (payload, expected) in [
            (
                br#"{"code":0,"data":{"secret":"kvx_secret_123"}}"#.as_slice(),
                "kvx_secret_123",
            ),
            (
                br#"{"code":0,"data":{"apiKey":"kvx_apikey_456"}}"#.as_slice(),
                "kvx_apikey_456",
            ),
            (
                br#"{"code":0,"data":{"key":"kvx_key_789"}}"#.as_slice(),
                "kvx_key_789",
            ),
            (
                br#"{"code":0,"data":{"secret":"   ","apiKey":"kvx_fallback_1"}}"#.as_slice(),
                "kvx_fallback_1",
            ),
        ] {
            let result = parse_key_create_response(201, payload).unwrap();
            assert_eq!(result, KeyCreateFetch::Created(expected.into()));
            let debug_out = format!("{result:?}");
            assert!(!debug_out.contains("kvx_"));
            assert!(debug_out.contains("[REDACTED]"));
        }

        assert_eq!(
            parse_key_create_response(401, b"").unwrap(),
            KeyCreateFetch::Unauthorized
        );
        assert!(parse_key_create_response(200, br#"{"code":0,"data":{"secret":""}}"#).is_err());
        assert!(
            parse_key_create_response(200, br#"{"code":0,"data":{"secret":"bad key with space"}}"#)
                .is_err()
        );
        assert!(parse_key_create_response(200, br#"{"code":0,"data":{}}"#).is_err());
        assert!(parse_key_create_response(500, br#"{"message":"boom"}"#).is_err());

        let session = AccountSession {
            access_token: "super_secret_access_token".into(),
            refresh_token: "super_secret_refresh_token".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        };
        let session_debug = format!("{session:?}");
        assert!(session_debug.contains("alice@example.com"));
        assert!(!session_debug.contains("super_secret_access_token"));
        assert!(!session_debug.contains("super_secret_refresh_token"));
        assert!(session_debug.contains("[REDACTED]"));
    }

    // Group 8: CDK normalization, redemption, purchase URLs & OIDC tokens
    #[test]
    fn normalizes_and_validates_cdk_codes_and_purchase_urls() {
        assert_eq!(
            normalize_cdk_code("　ｋｖｘ—１２３４－ａｂｃｄ　"),
            "KVX-1234-ABCD"
        );
        assert_eq!(
            validate_cdk_code(" kvx–abcd–efgh ").unwrap(),
            "KVX-ABCD-EFGH"
        );
        assert!(validate_cdk_code("   ").is_err());
        assert!(validate_cdk_code("KVX 1234").is_err());

        assert_eq!(
            extract_cdk_code_from_text("您的激活码是 KXV-1234-ABCD-5678，请复制兑换"),
            Some("KXV-1234-ABCD-5678".into())
        );
        assert_eq!(
            extract_cdk_code_from_text("  kvx－sandbox－pro  "),
            Some("KVX-SANDBOX-PRO".into())
        );

        for good in [
            "https://weidian.com/item.html?itemID=12345",
            "https://k.weidian.com/abcdef",
            "https://shop123.weidian.com/item.html?itemID=99",
            "https://console.korvexor.cn/plan",
            "https://www.korvexor.com/pricing",
        ] {
            assert_eq!(validate_purchase_url(good).unwrap(), good);
        }
        for bad in [
            "",
            "http://weidian.com/item.html?itemID=12345",
            "https://shop.partner.example.com/cdk?ref=desktop",
            "https://weidian.com.evil.example/item.html",
            "https://notweidian.com/item.html",
            "https://localhost/cdk",
            "https://127.0.0.1/cdk",
            "https://weidian.com:8443/cdk",
            "https://user:pass@weidian.com/cdk",
            "https://intranet/cdk",
        ] {
            assert!(
                validate_purchase_url(bad).is_err(),
                "expected purchase URL to be rejected: {bad}"
            );
        }
    }

    #[test]
    fn parses_summary_cdk_store_items_and_filters_untrusted_urls() {
        let payload = r#"{
            "code": 0,
            "data": {
                "account": { "email": "new@korvexor.cn", "tier": "free" },
                "workspace": { "mode": "setup_required", "callReady": false },
                "trial": { "enabled": true, "provisioned": false, "totalTokens": 0, "remainingTokens": 0, "exhausted": false },
                "links": {
                    "cdkPurchaseUrl": "https://weidian.com/?userid=123",
                    "cdkStoreItems": [
                        {
                            "sku": "gateway_trial_7d",
                            "title": "7天新手体验卡",
                            "priceLabel": "¥9.9",
                            "quotaLabel": "50万托管额度 · 开箱即用",
                            "badge": "推荐试水",
                            "url": "https://weidian.com/item.html?itemID=1001"
                        },
                        {
                            "sku": "evil_phish",
                            "title": "钓鱼商品",
                            "priceLabel": "¥1",
                            "quotaLabel": "假额度",
                            "badge": "",
                            "url": "https://evil.example.com/pay"
                        }
                    ]
                }
            }
        }"#
        .as_bytes();
        let SummaryFetch::Ok(summary) = parse_summary_response("new@korvexor.cn", 200, payload).unwrap() else {
            panic!("expected Ok summary");
        };
        assert_eq!(
            summary.cdk_purchase_url.as_deref(),
            Some("https://weidian.com/?userid=123")
        );
        assert_eq!(summary.cdk_store_items.len(), 1);
        assert_eq!(summary.cdk_store_items[0].sku, "gateway_trial_7d");
        assert_eq!(summary.cdk_store_items[0].title, "7天新手体验卡");
        assert_eq!(summary.cdk_store_items[0].price_label, "¥9.9");
        assert_eq!(summary.cdk_store_items[0].badge, "推荐试水");
    }

    #[test]
    fn parses_enveloped_cdk_redeem_403_subscription_and_oidc_tokens() {
        let enveloped = r#"{
            "code": 0,
            "message": "ok",
            "data": {
                "subscription": {
                    "active": { "endsAt": "2027-02-01T00:00:00Z" },
                    "entitlements": { "targetTier": "pro" }
                },
                "redeem": {
                    "effect": "UPGRADED",
                    "durationDays": 30,
                    "currentPeriodEnd": "2027-02-01T00:00:00Z",
                    "planDisplayName": "Pro 专业版",
                    "codePrefix": "KVX-PRO",
                    "trialTokensGranted": 500000,
                    "trialGrantSkippedReason": "TRIAL_CDK_GRANT_LIMIT_REACHED"
                }
            }
        }"#
        .as_bytes();
        let RedeemFetch::Redeemed(parsed) = parse_redeem_response(200, enveloped).unwrap() else {
            panic!("expected Redeemed");
        };
        assert_eq!(parsed.effect, "UPGRADED");
        assert_eq!(parsed.duration_days, 30);
        assert_eq!(parsed.plan_display_name.as_deref(), Some("Pro 专业版"));
        assert_eq!(parsed.target_tier.as_deref(), Some("pro"));
        assert_eq!(parsed.trial_tokens_granted, Some(500_000));
        assert_eq!(
            parsed.trial_grant_skipped_reason.as_deref(),
            Some("TRIAL_CDK_GRANT_LIMIT_REACHED")
        );
        assert!(format_redeem_message(&parsed).contains("已升级"));
        assert!(format_redeem_message(&parsed).contains("500000"));
        assert!(
            format_redeem_warning(parsed.trial_grant_skipped_reason.as_deref())
                .unwrap()
                .contains("未重复发放")
        );

        assert_eq!(
            parse_redeem_response(401, b"").unwrap(),
            RedeemFetch::Unauthorized
        );
        let forbidden = parse_redeem_response(403, br#"{"message":"Permission denied"}"#).unwrap_err();
        assert!(forbidden.contains("管理员"));

        let oidc_body = br#"{"access_token":"oidc_acc","refresh_token":"oidc_ref","token_type":"Bearer","expires_in":3600}"#;
        assert_eq!(
            parse_oidc_token_response(200, oidc_body).unwrap(),
            OidcTokenFetch::Tokens {
                access_token: "oidc_acc".into(),
                refresh_token: "oidc_ref".into(),
            }
        );
        assert_eq!(
            parse_oidc_token_response(400, br#"{"error":"invalid_grant"}"#).unwrap(),
            OidcTokenFetch::Unauthorized
        );
        assert_eq!(
            parse_userinfo_email(200, br#"{"sub":"u1","email":"sso@korvexor.cn"}"#).unwrap(),
            Some("sso@korvexor.cn".into())
        );
    }
}
