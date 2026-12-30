use crate::desktop::paths;

pub const MAX_REDACTED_MESSAGE_CHARS: usize = 512;

const SENSITIVE_QUERY_KEYS: &[&str] = &[
    "token",
    "code",
    "sig",
    "access_token",
    "refresh_token",
    "id_token",
    "api_key",
    "apikey",
    "key",
    "secret",
];

/// Strictly redacts secrets, tokens, emails, user home paths, URL query credentials,
/// and control characters, and caps the message at 512 characters.
pub fn redact_text(input: &str) -> String {
    let home = paths::home_dir()
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
    redact_with_home(input, home.as_deref())
}

/// Deterministic redaction helper (used by unit tests and `redact_text`).
pub fn redact_with_home(input: &str, home_dir: Option<&str>) -> String {
    let mut text = strip_control_chars(input);

    // 1. Replace exact local user home directory prefix (both native and slash-flipped forms).
    if let Some(home) = home_dir.map(str::trim).filter(|h| h.len() >= 3) {
        let trimmed = home.trim_end_matches(['\\', '/']);
        if !trimmed.is_empty() {
            text = replace_ascii_case_insensitive(&text, trimmed, "<HOME>");
            let fwd = trimmed.replace('\\', "/");
            if fwd != trimmed {
                text = replace_ascii_case_insensitive(&text, &fwd, "<HOME>");
            }
            let back = trimmed.replace('/', "\\");
            if back != trimmed {
                text = replace_ascii_case_insensitive(&text, &back, "<HOME>");
            }
        }
    }

    // 2. Redact generic OS user home paths (Windows, macOS, Linux).
    text = redact_user_paths(&text);

    // 3. Redact JWTs before generic tokens so 3-part tokens are cleanly tagged.
    text = redact_jwts(&text);

    // 4. Redact Bearer / Authorization headers.
    text = redact_bearer_headers(&text);

    // 5. Redact API keys (`kvx_*`, `sk-*`).
    text = redact_prefixed_keys(&text);

    // 6. Redact sensitive URL query parameters (`token`, `code`, `sig`, `access_token`, ...).
    text = redact_query_params(&text);

    // 7. Redact email addresses.
    text = redact_emails(&text);

    // 8. Cap at 512 Unicode scalar values.
    truncate_chars(&text, MAX_REDACTED_MESSAGE_CHARS)
}

fn strip_control_chars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = false;
    for ch in input.chars() {
        if ch == '\r' || ch == '\n' || ch == '\t' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else if ch.is_control() {
            continue;
        } else {
            out.push(ch);
            prev_space = ch == ' ';
        }
    }
    out.trim().to_owned()
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut count = 0usize;
    for (idx, _) in input.char_indices() {
        if count == max_chars {
            let cutoff = input[..idx]
                .char_indices()
                .rev()
                .nth(2)
                .map(|(i, _)| i)
                .unwrap_or(0);
            let mut truncated = input[..cutoff].to_owned();
            truncated.push_str("...");
            return truncated;
        }
        count += 1;
    }
    input.to_owned()
}

fn replace_ascii_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || needle.len() > haystack.len() {
        return haystack.to_owned();
    }
    let h_bytes = haystack.as_bytes();
    let n_bytes = needle.as_bytes();
    let mut out = String::with_capacity(haystack.len());
    let mut i = 0;
    while i < h_bytes.len() {
        if i + n_bytes.len() <= h_bytes.len()
            && haystack.is_char_boundary(i)
            && haystack.is_char_boundary(i + n_bytes.len())
            && h_bytes[i..i + n_bytes.len()].eq_ignore_ascii_case(n_bytes)
        {
            out.push_str(replacement);
            i += n_bytes.len();
        } else {
            let ch = haystack[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn is_path_terminator(b: u8) -> bool {
    matches!(
        b,
        b'\\' | b'/' | b' ' | b'"' | b'\'' | b',' | b';' | b')' | b']' | b'>' | b'\n' | b'\r' | b'\t'
    )
}

fn redact_user_paths(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        // Windows: `[A-Za-z]:\Users\<user>` or `[A-Za-z]:/Users/<user>`
        if i + 9 <= bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && (bytes[i + 2] == b'\\' || bytes[i + 2] == b'/')
            && bytes[i + 3..i + 8].eq_ignore_ascii_case(b"users")
            && (bytes[i + 8] == b'\\' || bytes[i + 8] == b'/')
        {
            let sep = bytes[i + 8] as char;
            let mut end = i + 9;
            while end < bytes.len() && !is_path_terminator(bytes[end]) {
                end += 1;
            }
            if end > i + 9 {
                out.push(bytes[i] as char);
                out.push(':');
                out.push(sep);
                out.push_str("Users");
                out.push(sep);
                out.push_str("<USER>");
                i = end;
                continue;
            }
        }

        // macOS `/Users/<user>` or Linux `/home/<user>`
        let prefix_len = if i + 7 <= bytes.len() && &bytes[i..i + 7] == b"/Users/" {
            Some((7, "/Users/<USER>"))
        } else if i + 6 <= bytes.len() && &bytes[i..i + 6] == b"/home/" {
            Some((6, "/home/<USER>"))
        } else {
            None
        };
        if let Some((plen, replacement)) = prefix_len {
            let mut end = i + plen;
            while end < bytes.len() && !is_path_terminator(bytes[end]) {
                end += 1;
            }
            if end > i + plen {
                out.push_str(replacement);
                i = end;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_base64url_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn redact_jwts(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 3 <= bytes.len() && &bytes[i..i + 3] == b"eyJ" {
            let mut p1 = i + 3;
            while p1 < bytes.len() && is_base64url_byte(bytes[p1]) {
                p1 += 1;
            }
            if p1 - i >= 9 && p1 < bytes.len() && bytes[p1] == b'.' {
                let mut p2 = p1 + 1;
                while p2 < bytes.len() && is_base64url_byte(bytes[p2]) {
                    p2 += 1;
                }
                if p2 - (p1 + 1) >= 6 && p2 < bytes.len() && bytes[p2] == b'.' {
                    let mut p3 = p2 + 1;
                    while p3 < bytes.len() && is_base64url_byte(bytes[p3]) {
                        p3 += 1;
                    }
                    if p3 - (p2 + 1) >= 6 {
                        out.push_str("[REDACTED_JWT]");
                        i = p3;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+' | b'/' | b'=' | b'~')
}

fn redact_bearer_headers(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        // Match `Bearer <token>` (case-insensitive)
        if i + 7 <= bytes.len()
            && bytes[i..i + 6].eq_ignore_ascii_case(b"bearer")
            && bytes[i + 6].is_ascii_whitespace()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 6;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let start = j;
            while j < bytes.len() && is_token_char(bytes[j]) {
                j += 1;
            }
            if j > start {
                out.push_str("Bearer [REDACTED_TOKEN]");
                i = j;
                continue;
            }
        }
        // Match `Authorization: <value>` or `authorization=<value>`
        if i + 14 <= bytes.len()
            && bytes[i..i + 13].eq_ignore_ascii_case(b"authorization")
            && (bytes[i + 13] == b':' || bytes[i + 13] == b'=')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let sep = bytes[i + 13] as char;
            let mut j = i + 14;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            // Skip optional scheme word (e.g. Basic/Bearer/Token) + space + credential
            let start = j;
            while j < bytes.len() && is_token_char(bytes[j]) {
                j += 1;
            }
            let mut after_first = j;
            if after_first < bytes.len() && bytes[after_first] == b' ' {
                let mut k = after_first + 1;
                while k < bytes.len() && bytes[k] == b' ' {
                    k += 1;
                }
                let second_start = k;
                while k < bytes.len() && is_token_char(bytes[k]) {
                    k += 1;
                }
                if k > second_start {
                    after_first = k;
                }
            }
            if after_first > start {
                out.push_str("Authorization");
                out.push(sep);
                out.push_str(" [REDACTED_TOKEN]");
                i = after_first;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_prefixed_keys(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        let matched = if i + 4 <= bytes.len()
            && &bytes[i..i + 4] == b"kvx_"
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            Some((4, 8))
        } else if i + 3 <= bytes.len()
            && &bytes[i..i + 3] == b"sk-"
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            Some((3, 12))
        } else {
            None
        };
        if let Some((plen, min_rest)) = matched {
            let mut end = i + plen;
            while end < bytes.len() && is_base64url_byte(bytes[end]) {
                end += 1;
            }
            if end - (i + plen) >= min_rest {
                out.push_str("[REDACTED_KEY]");
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_query_params(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if (bytes[i] == b'?' || bytes[i] == b'&') && i + 2 < bytes.len() {
            let key_start = i + 1;
            let mut eq = key_start;
            while eq < bytes.len() && (bytes[eq].is_ascii_alphanumeric() || bytes[eq] == b'_') {
                eq += 1;
            }
            if eq > key_start && eq < bytes.len() && bytes[eq] == b'=' {
                let key = &input[key_start..eq];
                if SENSITIVE_QUERY_KEYS
                    .iter()
                    .any(|sensitive| key.eq_ignore_ascii_case(sensitive))
                {
                    let val_start = eq + 1;
                    let mut val_end = val_start;
                    while val_end < bytes.len()
                        && !matches!(
                            bytes[val_end],
                            b'&' | b'#' | b' ' | b'"' | b'\'' | b')' | b'>' | b',' | b';'
                        )
                    {
                        val_end += 1;
                    }
                    out.push(bytes[i] as char);
                    out.push_str(key);
                    out.push('=');
                    out.push_str("[REDACTED]");
                    i = val_end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_email_local_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_email_domain_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')
}

fn redact_emails(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if is_email_local_byte(bytes[i]) {
            let start = i;
            let mut j = i;
            while j < bytes.len() && is_email_local_byte(bytes[j]) {
                j += 1;
            }
            if j > start && j < bytes.len() && bytes[j] == b'@' {
                let domain_start = j + 1;
                let mut k = domain_start;
                while k < bytes.len() && is_email_domain_byte(bytes[k]) {
                    k += 1;
                }
                let domain = &input[domain_start..k];
                let valid_domain = domain
                    .rsplit_once('.')
                    .is_some_and(|(host, tld)| {
                        !host.is_empty()
                            && !host.starts_with('.')
                            && !host.contains("..")
                            && tld.len() >= 2
                            && tld.bytes().all(|b| b.is_ascii_alphabetic())
                    });
                if valid_domain {
                    out.push_str("[REDACTED_EMAIL]");
                    i = k;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_keys_bearer_jwts_emails_paths_query_tokens_and_controls() {
        let raw = "Auth failed for alice.smith+test@example.com with kvx_live_1234567890ab \
            and sk-proj_abcdefghijklmno Bearer secret_tok_999 \
            jwt=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NSJ9.signature_abcdef \
            path C:\\Users\\Alice\\AppData\\Local\\korvexor and /Users/bob/.codex and /home/carol/app \
            url https://accounts.korvexor.cn/cb?code=abc123&access_token=xyz999&sig=deadbeef&ok=1\n\x07end";

        let cleaned = redact_with_home(raw, Some(r"C:\Users\Alice"));
        assert!(!cleaned.contains("alice.smith"));
        assert!(!cleaned.contains("kvx_live_1234567890ab"));
        assert!(!cleaned.contains("sk-proj_abcdefghijklmno"));
        assert!(!cleaned.contains("secret_tok_999"));
        assert!(!cleaned.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!cleaned.contains("Alice"));
        assert!(!cleaned.contains("/Users/bob"));
        assert!(!cleaned.contains("/home/carol"));
        assert!(!cleaned.contains("abc123"));
        assert!(!cleaned.contains("xyz999"));
        assert!(!cleaned.contains("deadbeef"));
        assert!(!cleaned.contains('\x07'));
        assert!(!cleaned.contains('\n'));
        assert!(cleaned.contains("[REDACTED_EMAIL]"));
        assert!(cleaned.contains("[REDACTED_KEY]"));
        assert!(cleaned.contains("Bearer [REDACTED_TOKEN]"));
        assert!(cleaned.contains("[REDACTED_JWT]"));
        assert!(cleaned.contains("<HOME>"));
        assert!(cleaned.contains("/Users/<USER>"));
        assert!(cleaned.contains("/home/<USER>"));
        assert!(cleaned.contains("code=[REDACTED]"));
        assert!(cleaned.contains("access_token=[REDACTED]"));
        assert!(cleaned.contains("sig=[REDACTED]"));
        assert!(cleaned.contains("ok=1"));
    }

    #[test]
    fn caps_long_messages_at_512_chars() {
        let long = "a".repeat(800);
        let cleaned = redact_with_home(&long, None);
        assert!(cleaned.chars().count() <= MAX_REDACTED_MESSAGE_CHARS);
        assert!(cleaned.ends_with("..."));
    }
}
