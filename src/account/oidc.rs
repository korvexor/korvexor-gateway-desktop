//! RFC 8252 Native Desktop OIDC + PKCE (S256) Loopback Callback primitives (Phase B).
//!
//! Connects `korvexor-gateway-desktop` to `korvexor-accounts` (`client_id=desktop`)
//! via an ephemeral `127.0.0.1:<port>/callback` loopback listener, enabling unified SSO,
//! Turnstile, MFA, and server-side token revocation.

use super::ACCOUNTS_ROOT;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const OIDC_CLIENT_ID: &str = "desktop";
pub const OIDC_SCOPE: &str = "openid profile offline_access";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PkcePair {
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
}

impl PkcePair {
    pub fn generate() -> Self {
        let now_nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        let verifier_seed = format!("kvx-pkce-v1-{now_nanos}-{pid}");
        let state_seed = format!("kvx-state-v1-{now_nanos}-{pid}");
        let verifier_bytes = Sha256::digest(verifier_seed.as_bytes());
        let state_bytes = Sha256::digest(state_seed.as_bytes());
        let code_verifier = base64url_no_pad(&verifier_bytes);
        let code_challenge = compute_s256_challenge(&code_verifier);
        let state = base64url_no_pad(&state_bytes[..16]);
        Self {
            code_verifier,
            code_challenge,
            state,
        }
    }
}

pub fn compute_s256_challenge(code_verifier: &str) -> String {
    let digest = Sha256::digest(code_verifier.as_bytes());
    base64url_no_pad(&digest)
}

fn base64url_no_pad(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((input.len() * 4).div_ceil(3));
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

pub fn build_authorize_url(redirect_uri: &str, pkce: &PkcePair) -> Result<String, String> {
    let mut url = url::Url::parse(&format!("{ACCOUNTS_ROOT}/oauth/authorize"))
        .map_err(|e| format!("invalid accounts authorize URL: {e}"))?;
    url.query_pairs_mut()
        .append_pair("client_id", OIDC_CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", OIDC_SCOPE)
        .append_pair("code_challenge", &pkce.code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", &pkce.state);
    Ok(url.into())
}

pub struct LoopbackAuthListener {
    listener: TcpListener,
    redirect_uri: String,
}

impl LoopbackAuthListener {
    pub fn bind() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("failed to bind loopback OIDC callback listener: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("failed to read loopback port: {e}"))?
            .port();
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}/callback"),
        })
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Accept one HTTP callback request, verify `state`, and return the authorization `code`.
    pub fn wait_for_code(&self, expected_state: &str, timeout: Duration) -> Result<String, String> {
        let (mut stream, _) = self
            .listener
            .accept()
            .map_err(|e| format!("loopback accept failed: {e}"))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let mut buf = [0u8; 4096];
        let n = stream
            .read(&mut buf)
            .map_err(|e| format!("loopback read failed: {e}"))?;
        let req_str = String::from_utf8_lossy(&buf[..n]);
        let result = parse_callback_request(&req_str, expected_state);
        let body = if result.is_ok() {
            "<html><body><h3>Korvexor 登录已完成，可关闭此标签页并返回桌面端。</h3></body></html>"
        } else {
            "<html><body><h3>Korvexor 登录校验失败，请返回桌面端重试。</h3></body></html>"
        };
        let status = if result.is_ok() {
            "200 OK"
        } else {
            "400 Bad Request"
        };
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes());
        result
    }
}

pub fn parse_callback_request(raw_http: &str, expected_state: &str) -> Result<String, String> {
    let first_line = raw_http
        .lines()
        .next()
        .ok_or_else(|| "empty loopback callback request".to_string())?;
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" || !target.starts_with("/callback") {
        return Err("unexpected callback request path".to_string());
    }
    let parsed = url::Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|e| format!("invalid callback query: {e}"))?;
    let mut code = None;
    let mut state = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            _ => {}
        }
    }
    let actual_state = state.ok_or_else(|| "missing OIDC state parameter".to_string())?;
    if actual_state != expected_state {
        return Err("OIDC state mismatch".to_string());
    }
    code.filter(|c| !c.trim().is_empty())
        .ok_or_else(|| "missing OIDC authorization code".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_pkce_s256_authorize_url_and_parses_loopback_callback() {
        let pkce = PkcePair::generate();
        assert_eq!(
            pkce.code_challenge,
            compute_s256_challenge(&pkce.code_verifier)
        );

        let listener = LoopbackAuthListener::bind().unwrap();
        let redirect = listener.redirect_uri().to_string();
        assert!(redirect.starts_with("http://127.0.0.1:"));
        assert!(redirect.ends_with("/callback"));

        let auth_url = build_authorize_url(&redirect, &pkce).unwrap();
        assert!(auth_url.contains("client_id=desktop"));
        assert!(auth_url.contains("code_challenge_method=S256"));
        assert!(auth_url.contains(&format!("state={}", pkce.state)));

        let raw = format!(
            "GET /callback?code=auth_code_123&state={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            pkce.state
        );
        assert_eq!(
            parse_callback_request(&raw, &pkce.state).unwrap(),
            "auth_code_123"
        );
        assert!(parse_callback_request(&raw, "wrong_state").is_err());
    }
}
