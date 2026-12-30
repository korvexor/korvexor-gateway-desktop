use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use url::Url;

const MAX_INSTALLER_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const ALLOWED_INSTALLER_HOST_SUFFIXES: &[&str] = &["korvexor.cn", "korvexor.com"];

pub(crate) fn is_allowed_installer_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.ends_with('.') || lower.starts_with('.') || lower.contains("..") {
        return false;
    }
    ALLOWED_INSTALLER_HOST_SUFFIXES
        .iter()
        .any(|suffix| lower == *suffix || lower.ends_with(&format!(".{suffix}")))
}

pub(crate) fn macos_vendor_pin(product: &str) -> Option<(&'static str, &'static [&'static str])> {
    match product {
        "codex" => Some(("2DC432GLL2", &["com.openai.codex", "com.openai.chat"])),
        "claude" => Some(("Q6L2SF6YDW", &["com.anthropic.claudefordesktop"])),
        _ => None,
    }
}
mod bundle;
pub use bundle::extract_codex_bundle;
mod downloads;
pub use downloads::{SavedInstaller, latest_saved_installer, save_verified_installer};
pub mod transfer;

pub fn installer_authorization_failure(status: u16) -> &'static str {
    match status {
        401 => "登录状态或下载凭据已失效，请重新登录 Korvexor 账号后再试；也可使用官方下载。",
        402 => "当前账号暂无可用额度，请先兑换 CDK 或升级套餐后再试；也可使用官方下载。",
        403 => {
            "当前账号或凭据暂无下载权限（HTTP 403），请确认账号已登录且额度有效；也可使用官方下载。"
        }
        404 => "Gateway 暂未提供这个安装包。可以使用官方下载。",
        429 => "下载请求过多，请稍后再试。",
        502 | 504 => "Gateway 下载服务连接失败，请稍后重试，或使用官方下载。",
        503 => "Gateway 下载服务尚未就绪，请联系管理员完成接入；暂时可使用官方下载。",
        _ => "Gateway 下载暂不可用。请稍后重试，或使用官方下载。",
    }
}

/// Runs `authorize` with `initial_key`, and on HTTP 401 calls `refresh_key` once to obtain a
/// fresh Gateway API Key (e.g. minted via the logged-in account session) before retrying once.
pub fn authorize_with_single_refresh<G, FAuth, FRefresh>(
    initial_key: &str,
    mut authorize: FAuth,
    mut refresh_key: FRefresh,
) -> Result<(G, String), String>
where
    FAuth: FnMut(&str) -> Result<G, (Option<u16>, String)>,
    FRefresh: FnMut() -> Result<Option<String>, String>,
{
    match authorize(initial_key) {
        Ok(grant) => Ok((grant, initial_key.to_owned())),
        Err((Some(401), orig_err)) => match refresh_key() {
            Ok(Some(fresh_key)) if fresh_key != initial_key => match authorize(&fresh_key) {
                Ok(grant) => Ok((grant, fresh_key)),
                Err((_, err)) => Err(err),
            },
            Ok(_) => Err(orig_err),
            Err(refresh_err) => Err(refresh_err),
        },
        Err((_, err)) => Err(err),
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerGrant {
    pub download_url: String,
    pub download_token: String,
    pub filename: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub installer_type: String,
    pub signer: String,
    pub version: String,
    pub bundle_id: Option<String>,
}

impl InstallerGrant {
    pub fn same_artifact(&self, other: &Self) -> bool {
        self.sha256.eq_ignore_ascii_case(&other.sha256)
            && self.size_bytes == other.size_bytes
            && self.installer_type == other.installer_type
            && self.signer.eq_ignore_ascii_case(&other.signer)
            && self.version == other.version
            && self.bundle_id == other.bundle_id
    }

    pub fn validate(&self, product: &str, platform: &str, arch: &str) -> Result<(), String> {
        if !matches!(product, "codex" | "claude") || !matches!(arch, "x64" | "arm64") {
            return Err("不支持该客户端或架构".into());
        }
        self.validate_metadata(product, platform)?;
        if self.installer_type == "zip"
            && (product != "codex"
                || platform != "windows"
                || self.bundle_id.as_deref() != Some("OpenAI.Codex_2p2nqsd0c76g0"))
        {
            return Err("离线安装包不属于支持的 Codex 应用".into());
        }
        let url = Url::parse(&self.download_url).map_err(|_| "下载地址格式不正确")?;
        let path = format!("/v1/installers/{product}/{platform}/{arch}/{}", self.sha256);
        let host_ok = matches!(url.host(), Some(url::Host::Domain(domain)) if is_allowed_installer_host(domain));
        if url.scheme() != "https"
            || !host_ok
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.path().eq_ignore_ascii_case(&path)
        {
            return Err("下载地址与授权的安装包不匹配".into());
        }
        Ok(())
    }

    fn validate_metadata(&self, product: &str, platform: &str) -> Result<(), String> {
        let valid_type = match platform {
            "windows" => matches!(
                self.installer_type.as_str(),
                "msix" | "msixbundle" | "msi" | "exe" | "zip"
            ),
            "macos" => matches!(self.installer_type.as_str(), "dmg" | "pkg"),
            _ => false,
        };
        if !valid_type
            || self.filename.is_empty()
            || self.filename.len() > 180
            || !self
                .filename
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b" ._-+()".contains(&byte))
            || !self
                .filename
                .to_ascii_lowercase()
                .ends_with(&format!(".{}", self.installer_type))
            || !valid_digest(&self.sha256)
            || self.size_bytes == 0
            || self.size_bytes > MAX_INSTALLER_BYTES
            || self.download_token.is_empty()
            || self.download_token.len() > 4096
            || !self
                .download_token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-~".contains(&byte))
            || self.version.is_empty()
            || self.version.len() > 64
            || !self
                .version
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".+-_".contains(&byte))
        {
            return Err("安装包授权信息不符合安全要求".into());
        }
        match platform {
            "windows" if valid_digest(&self.signer) => {}
            "macos"
                if self.signer.len() == 10
                    && self
                        .signer
                        .bytes()
                        .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()) =>
            {
                let (pinned_team, allowed_bundles) =
                    macos_vendor_pin(product).ok_or("安装包缺少受信任的厂商签名标识")?;
                if self.signer != pinned_team {
                    return Err("macOS 安装包的厂商签名标识不受信任".into());
                }
                if self.installer_type == "dmg" {
                    let Some(bundle) = self.bundle_id.as_deref() else {
                        return Err("DMG 缺少受信任的应用标识".into());
                    };
                    if !valid_bundle_id(bundle) || !allowed_bundles.contains(&bundle) {
                        return Err("DMG 应用标识与官方厂商不匹配".into());
                    }
                } else if let Some(bundle) = self.bundle_id.as_deref()
                    && (!valid_bundle_id(bundle) || !allowed_bundles.contains(&bundle))
                {
                    return Err("安装包应用标识与官方厂商不匹配".into());
                }
            }
            _ => return Err("安装包缺少受信任的厂商签名标识".into()),
        }
        Ok(())
    }
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_bundle_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
}

pub fn verify_installer_bytes(reader: impl Read, grant: &InstallerGrant) -> Result<(), String> {
    verify_bytes(reader, grant.size_bytes, &grant.sha256)
}

pub(crate) fn verify_bytes(reader: impl Read, size: u64, expected: &str) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut reader = reader.take(size.saturating_add(1));
    let mut buffer = [0; 64 * 1024];
    let mut length = 0;
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|_| "无法读取安装包以进行完整性检查")?;
        if count == 0 {
            break;
        }
        length += count as u64;
        hash.update(&buffer[..count]);
    }
    let hex = b"0123456789abcdef";
    let digest: Vec<u8> = hash
        .finalize()
        .iter()
        .flat_map(|byte| [hex[(byte >> 4) as usize], hex[(byte & 15) as usize]])
        .collect();
    if length != size || !digest.eq_ignore_ascii_case(expected.as_bytes()) {
        return Err("安装包的长度或 SHA-256 不匹配".into());
    }
    Ok(())
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
mod live;

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
pub use live::{download_installer, download_installer_with_refresh};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grant_validation_accepts_server_aligned_token_filename_and_case_insensitive_sha() {
        let sha_upper = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        let sha_lower = sha_upper.to_ascii_lowercase();
        let long_name = format!("OpenAI+Codex_(x64)-{}.msix", "a".repeat(130));
        assert!(long_name.len() > 120 && long_name.len() <= 180);
        let grant = InstallerGrant {
            download_url: format!(
                "https://dl.korvexor.com/v1/installers/codex/windows/x64/{sha_lower}"
            ),
            download_token: "v1~token_with.tilde-123".into(),
            filename: long_name,
            sha256: sha_upper.into(),
            size_bytes: 1024,
            installer_type: "msix".into(),
            signer: "0123456789abcdef".repeat(4),
            version: "1.0.0+build.1".into(),
            bundle_id: None,
        };
        grant
            .validate("codex", "windows", "x64")
            .expect("server-aligned grant should validate");
    }
}
