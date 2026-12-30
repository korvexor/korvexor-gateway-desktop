//! RFC 8252 Native Desktop OIDC + PKCE (S256) Loopback Callback primitives.
//!
//! Connects `korvexor-gateway-desktop` to `korvexor-accounts` (`client_id=desktop`)
//! via an ephemeral `127.0.0.1:<port>/callback` loopback listener, enabling unified SSO,
//! Turnstile, MFA, and server-side token revocation.

use super::ACCOUNTS_ROOT;
use sha2::{Digest, Sha256};
use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const OIDC_CLIENT_ID: &str = "desktop";
pub const OIDC_SCOPE: &str = "openid profile offline_access";

#[derive(Clone, PartialEq, Eq)]
pub struct PkcePair {
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
}

impl fmt::Debug for PkcePair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PkcePair")
            .field("code_verifier", &"[REDACTED]")
            .field("code_challenge", &self.code_challenge)
            .field("state", &"[REDACTED]")
            .finish()
    }
}

impl PkcePair {
    /// Generates a cryptographically strong PKCE verifier (256-bit OS CSPRNG) and state (128-bit).
    pub fn generate() -> Self {
        let mut verifier_bytes = [0u8; 32];
        let mut state_bytes = [0u8; 16];
        getrandom::fill(&mut verifier_bytes).expect("OS CSPRNG unavailable for PKCE verifier");
        getrandom::fill(&mut state_bytes).expect("OS CSPRNG unavailable for OIDC state");
        let code_verifier = base64url_no_pad(&verifier_bytes);
        let code_challenge = compute_s256_challenge(&code_verifier);
        let state = base64url_no_pad(&state_bytes);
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
        .map_err(|e| format!("登录地址无效：{e}"))?;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallbackPageKind {
    Success,
    Cancelled,
    StaleState,
    Error,
}

/// Renders a self-contained, light/dark-adaptive Korvexor branded HTML page for the
/// RFC 8252 loopback OAuth callback response.
pub fn render_callback_html(kind: CallbackPageKind) -> String {
    let (title_zh, title_en, desc_zh, desc_en, accent_light, accent_dark, badge_bg_light, badge_bg_dark, icon_svg, auto_close_script) =
        match kind {
            CallbackPageKind::Success => (
                "登录成功 · 正在返回 Korvexor 桌面端",
                "Sign-in complete · Returning to Korvexor Desktop",
                "如果页面未自动关闭，可安全关闭此标签页。",
                "You may safely close this tab if it doesn't close automatically.",
                "#047857",
                "#34d399",
                "#ecfdf5",
                "rgba(16,185,129,0.16)",
                r#"<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="20 6 9 17 4 12"/></svg>"#,
                r#"<script>setTimeout(function(){try{window.close();}catch(e){}},500);</script>"#,
            ),
            CallbackPageKind::Cancelled => (
                "已取消登录 · 可关闭此标签页并返回桌面端",
                "Sign-in cancelled · Close this tab and return to Korvexor Desktop",
                "你已取消本次浏览器授权，随时可在桌面端重新发起登录。",
                "Browser authorization was cancelled. You can start sign-in again from the desktop app anytime.",
                "#b45309",
                "#fbbf24",
                "#fffbeb",
                "rgba(245,158,11,0.16)",
                r#"<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><line x1="8.5" y1="12" x2="15.5" y2="12"/></svg>"#,
                "",
            ),
            CallbackPageKind::StaleState => (
                "登录链接已失效，请返回桌面端重试",
                "Sign-in link expired · Please return to Korvexor Desktop and retry",
                "该登录回调无效或已过期，请回到正在进行的登录页面或重新在桌面端发起登录。",
                "This callback is invalid or expired. Please return to the active sign-in flow or restart from the desktop app.",
                "#b91c1c",
                "#f87171",
                "#fef2f2",
                "rgba(239,68,68,0.16)",
                r#"<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><line x1="15" y1="9" x2="9" y2="15"/><line x1="9" y1="9" x2="15" y2="15"/></svg>"#,
                "",
            ),
            CallbackPageKind::Error => (
                "登录链接已失效，请返回桌面端重试",
                "Sign-in failed · Please return to Korvexor Desktop and retry",
                "浏览器授权未完成，请返回 Korvexor 桌面端重新点击「浏览器一键登录」。",
                "Browser authorization could not be completed. Please return to Korvexor Desktop and try again.",
                "#b91c1c",
                "#f87171",
                "#fef2f2",
                "rgba(239,68,68,0.16)",
                r#"<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 9v4"/><path d="M12 17h.01"/><circle cx="12" cy="12" r="9"/></svg>"#,
                "",
            ),
        };

    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Korvexor Gateway</title>
<style>
:root{{--bg:#f3f5f8;--card:#ffffff;--border:#e2e8f0;--ink:#0f172a;--sub:#475569;--muted:#64748b;--brand:#0e7490;--accent:{accent_light};--badge-bg:{badge_bg_light};--shadow:0 12px 32px rgba(15,23,42,0.08);}}
@media (prefers-color-scheme:dark){{:root{{--bg:#0b1120;--card:#111827;--border:#1f2937;--ink:#f8fafc;--sub:#cbd5e1;--muted:#94a3b8;--brand:#22d3ee;--accent:{accent_dark};--badge-bg:{badge_bg_dark};--shadow:0 16px 40px rgba(0,0,0,0.45);}}}}
*{{box-sizing:border-box;margin:0;padding:0;}}
body{{min-height:100vh;display:flex;align-items:center;justify-content:center;padding:24px;background:var(--bg);color:var(--ink);font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif;-webkit-font-smoothing:antialiased;}}
.card{{width:100%;max-width:440px;background:var(--card);border:1px solid var(--border);border-radius:16px;padding:32px 28px;box-shadow:var(--shadow);text-align:center;}}
.brand{{display:inline-flex;align-items:center;gap:8px;margin-bottom:22px;font-weight:700;font-size:15px;letter-spacing:-0.01em;color:var(--ink);}}
.brand-dot{{width:10px;height:10px;border-radius:3px;background:var(--brand);display:inline-block;}}
.brand-tag{{font-size:11px;font-weight:600;color:var(--brand);padding:2px 7px;border-radius:999px;border:1px solid color-mix(in srgb,var(--brand) 30%,transparent);}}
.icon{{width:56px;height:56px;border-radius:999px;margin:0 auto 18px;display:flex;align-items:center;justify-content:center;background:var(--badge-bg);color:var(--accent);}}
h1{{font-size:18px;line-height:1.45;font-weight:700;color:var(--ink);margin-bottom:6px;}}
.en-title{{font-size:13px;line-height:1.45;font-weight:500;color:var(--sub);margin-bottom:16px;}}
.desc{{font-size:13px;line-height:1.6;color:var(--sub);margin-bottom:6px;}}
.en-desc{{font-size:12px;line-height:1.5;color:var(--muted);}}
</style>
</head>
<body>
<main class="card">
  <div class="brand"><span class="brand-dot"></span><span>Korvexor</span><span class="brand-tag">Gateway</span></div>
  <div class="icon">{icon_svg}</div>
  <h1>{title_zh}</h1>
  <p class="en-title">{title_en}</p>
  <p class="desc">{desc_zh}</p>
  <p class="en-desc">{desc_en}</p>
</main>
{auto_close_script}
</body>
</html>"#
    )
}

#[derive(Debug, PartialEq, Eq)]
enum CallbackOutcome {
    Code(String),
    Ignore,
    BadState,
    Cancelled,
    Rejected(String),
}

const MAX_CALLBACK_REQUEST_BYTES: usize = 8192;

fn read_http_head(stream: &mut impl Read) -> Option<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while buf.len() < MAX_CALLBACK_REQUEST_BYTES {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_CALLBACK_REQUEST_BYTES - buf.len());
                buf.extend_from_slice(&chunk[..take]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    if buf.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&buf).into_owned())
}

impl LoopbackAuthListener {
    pub fn bind() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("无法启动本机登录回调，请重试（{e}）"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("无法读取本机登录端口，请重试（{e}）"))?
            .port();
        Ok(Self {
            listener,
            redirect_uri: format!("http://127.0.0.1:{port}/callback"),
        })
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub fn wait_for_code(&self, expected_state: &str, timeout: Duration) -> Result<String, String> {
        let cancel = AtomicBool::new(false);
        self.wait_for_code_cancellable(expected_state, timeout, &cancel)
    }

    /// Loops accepting loopback connections until a valid `/callback` arrives, timeout expires,
    /// or `cancel` is triggered. Safely ignores empty browser preconnects and non-`/callback`
    /// requests (such as `/favicon.ico`, returning 404 without aborting login).
    pub fn wait_for_code_cancellable(
        &self,
        expected_state: &str,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        self.listener
            .set_nonblocking(true)
            .map_err(|e| format!("无法初始化本机登录监听，请重试（{e}）"))?;
        let deadline = Instant::now() + timeout;

        loop {
            if cancel.load(Ordering::Acquire) {
                return Err("已取消浏览器登录".into());
            }
            if Instant::now() >= deadline {
                return Err("等待浏览器登录回调超时，请重试".into());
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                    let Some(req_str) = read_http_head(&mut stream) else {
                        continue;
                    };
                    match classify_callback_request(&req_str, expected_state) {
                        CallbackOutcome::Ignore => {
                            let body = "Not Found";
                            let resp = format!(
                                "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            continue;
                        }
                        CallbackOutcome::BadState => {
                            let body = render_callback_html(CallbackPageKind::StaleState);
                            let resp = format!(
                                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            continue;
                        }
                        CallbackOutcome::Code(code) => {
                            let body = render_callback_html(CallbackPageKind::Success);
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            return Ok(code);
                        }
                        CallbackOutcome::Cancelled => {
                            let body = render_callback_html(CallbackPageKind::Cancelled);
                            let resp = format!(
                                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            return Err("已取消浏览器登录".into());
                        }
                        CallbackOutcome::Rejected(err) => {
                            let body = render_callback_html(CallbackPageKind::Error);
                            let resp = format!(
                                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                            return Err(err);
                        }
                    }
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(err) => return Err(format!("接收浏览器登录结果失败，请重试（{err}）")),
            }
        }
    }
}

fn parse_callback_url(raw_http: &str) -> Option<url::Url> {
    let first_line = raw_http.lines().next()?;
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" || !target.starts_with('/') {
        return None;
    }
    let parsed = url::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    (parsed.path() == "/callback").then_some(parsed)
}

fn classify_callback_request(raw_http: &str, expected_state: &str) -> CallbackOutcome {
    let Some(parsed) = parse_callback_url(raw_http) else {
        return CallbackOutcome::Ignore;
    };
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return CallbackOutcome::BadState;
    }
    if let Some(oauth_error) = error.filter(|e| !e.trim().is_empty()) {
        if oauth_error.trim().eq_ignore_ascii_case("access_denied") {
            return CallbackOutcome::Cancelled;
        }
        return CallbackOutcome::Rejected(format!("浏览器登录未完成（{oauth_error}）"));
    }
    match code.filter(|c| !c.trim().is_empty()) {
        Some(c) => CallbackOutcome::Code(c),
        None => CallbackOutcome::Rejected("未收到登录授权码，请重试".to_string()),
    }
}

pub fn parse_callback_request(raw_http: &str, expected_state: &str) -> Result<String, String> {
    if raw_http.lines().next().is_none() {
        return Err("浏览器登录回调为空，请重试".to_string());
    }
    match classify_callback_request(raw_http, expected_state) {
        CallbackOutcome::Code(code) => Ok(code),
        CallbackOutcome::Ignore => Err("无效的登录回调请求，请重试".to_string()),
        CallbackOutcome::BadState => Err("登录校验失败，请重试".to_string()),
        CallbackOutcome::Cancelled => Err("已取消浏览器登录".to_string()),
        CallbackOutcome::Rejected(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    #[test]
    fn builds_pkce_s256_authorize_url_and_parses_loopback_callback() {
        let pkce_a = PkcePair::generate();
        let pkce_b = PkcePair::generate();
        assert_ne!(pkce_a.code_verifier, pkce_b.code_verifier);
        assert_ne!(pkce_a.state, pkce_b.state);
        assert!(pkce_a.code_verifier.len() >= 43);
        assert_eq!(
            pkce_a.code_challenge,
            compute_s256_challenge(&pkce_a.code_verifier)
        );

        let listener = LoopbackAuthListener::bind().unwrap();
        let redirect = listener.redirect_uri().to_string();
        assert!(redirect.starts_with("http://127.0.0.1:"));
        assert!(redirect.ends_with("/callback"));

        let auth_url = build_authorize_url(&redirect, &pkce_a).unwrap();
        assert!(auth_url.contains("client_id=desktop"));
        assert!(auth_url.contains("code_challenge_method=S256"));
        assert!(auth_url.contains(&format!("state={}", pkce_a.state)));

        let raw = format!(
            "GET /callback?code=auth_code_123&state={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            pkce_a.state
        );
        assert_eq!(
            parse_callback_request(&raw, &pkce_a.state).unwrap(),
            "auth_code_123"
        );
        assert!(parse_callback_request(&raw, "wrong_state").is_err());
    }

    #[test]
    fn loopback_ignores_favicon_and_preconnect_before_accepting_callback() {
        let listener = LoopbackAuthListener::bind().unwrap();
        let addr = listener.listener.local_addr().unwrap();
        let state = "state_xyz_123";

        let sender = std::thread::spawn(move || {
            // 1. Empty preconnect
            let _preconnect = TcpStream::connect(addr).unwrap();
            drop(_preconnect);

            // 2. Browser /favicon.ico probe and /callbackevil prefix spoof
            let mut fav = TcpStream::connect(addr).unwrap();
            fav.write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                .unwrap();
            let mut resp = [0u8; 512];
            let n = fav.read(&mut resp).unwrap();
            assert!(String::from_utf8_lossy(&resp[..n]).starts_with("HTTP/1.1 404"));

            let mut spoof = TcpStream::connect(addr).unwrap();
            spoof
                .write_all(
                    format!(
                        "GET /callbackevil?code=spoof&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .unwrap();
            let n = spoof.read(&mut resp).unwrap();
            assert!(String::from_utf8_lossy(&resp[..n]).starts_with("HTTP/1.1 404"));

            // 3. Stray bad-state /callback MUST NOT abort the login!
            let mut bad = TcpStream::connect(addr).unwrap();
            bad.write_all(b"GET /callback?code=stale&state=wrong_state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                .unwrap();
            let n = bad.read(&mut resp).unwrap();
            let bad_resp = String::from_utf8_lossy(&resp[..n]);
            assert!(bad_resp.starts_with("HTTP/1.1 400"));
            assert!(bad_resp.contains("Cache-Control: no-store"));
            assert!(bad_resp.contains("Referrer-Policy: no-referrer"));

            // 4. Real OIDC callback still succeeds after stray probes
            let mut cb = TcpStream::connect(addr).unwrap();
            let req = format!(
                "GET /callback?code=good_code_999&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
            );
            cb.write_all(req.as_bytes()).unwrap();
            let n = cb.read(&mut resp).unwrap();
            let ok_resp = String::from_utf8_lossy(&resp[..n]);
            assert!(ok_resp.starts_with("HTTP/1.1 200"));
            assert!(ok_resp.contains("Cache-Control: no-store"));
            assert!(ok_resp.contains("Referrer-Policy: no-referrer"));
        });

        let code = listener
            .wait_for_code(state, Duration::from_secs(5))
            .unwrap();
        assert_eq!(code, "good_code_999");
        sender.join().unwrap();

        let pkce = PkcePair::generate();
        let dbg = format!("{pkce:?}");
        assert!(!dbg.contains(&pkce.code_verifier));
        assert!(!dbg.contains(&pkce.state));
        assert!(dbg.contains("[REDACTED]"));
    }

    #[test]
    fn loopback_respects_cancel_flag() {
        let listener = LoopbackAuthListener::bind().unwrap();
        let cancel = AtomicBool::new(true);
        let err = listener
            .wait_for_code_cancellable("any", Duration::from_secs(5), &cancel)
            .unwrap_err();
        assert!(err.contains("取消"));
    }

    #[test]
    fn renders_branded_light_dark_callback_html_for_success_cancel_and_errors() {
        let success = render_callback_html(CallbackPageKind::Success);
        assert!(success.contains("<!DOCTYPE html>"));
        assert!(success.contains("prefers-color-scheme:dark"));
        assert!(success.contains("Korvexor"));
        assert!(success.contains("<svg"));
        assert!(success.contains("登录成功 · 正在返回 Korvexor 桌面端"));
        assert!(success.contains("window.close()"));
        assert!(success.contains("500"));
        assert!(success.contains("如果页面未自动关闭，可安全关闭此标签页。"));

        let cancelled = render_callback_html(CallbackPageKind::Cancelled);
        assert!(cancelled.contains("prefers-color-scheme:dark"));
        assert!(cancelled.contains("已取消登录 · 可关闭此标签页并返回桌面端"));
        assert!(!cancelled.contains("window.close()"));

        let stale = render_callback_html(CallbackPageKind::StaleState);
        assert!(stale.contains("登录链接已失效，请返回桌面端重试"));
        assert!(!stale.contains("window.close()"));

        let err = render_callback_html(CallbackPageKind::Error);
        assert!(err.contains("登录链接已失效，请返回桌面端重试"));
        assert!(!err.contains("window.close()"));
    }

    #[test]
    fn loopback_serves_distinct_cancelled_html_on_access_denied() {
        let listener = LoopbackAuthListener::bind().unwrap();
        let addr = listener.listener.local_addr().unwrap();
        let state = "state_cancel_456";

        let sender = std::thread::spawn(move || {
            let mut cb = TcpStream::connect(addr).unwrap();
            let req = format!(
                "GET /callback?error=access_denied&state={state} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
            );
            cb.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            cb.read_to_string(&mut resp).unwrap();
            assert!(resp.starts_with("HTTP/1.1 200"));
            assert!(resp.contains("Cache-Control: no-store"));
            assert!(resp.contains("Referrer-Policy: no-referrer"));
            assert!(resp.contains("已取消登录 · 可关闭此标签页并返回桌面端"));
        });

        let err = listener
            .wait_for_code(state, Duration::from_secs(5))
            .unwrap_err();
        assert!(err.contains("取消"));
        sender.join().unwrap();
    }
}
