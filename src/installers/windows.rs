use super::InstallerGrant;
use crate::process_output::bounded_output;
use sha2::{Digest, Sha256};
use std::ffi::{OsStr, c_void};
use std::fs::File;
use std::io::Read;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use std::time::Duration;

const VERIFY_CODEX_LICENSE: &str = include_str!("verify-codex-license.ps1");
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const VERIFY_FAILED: &str = "安装包的官方签名、应用身份、版本或许可证校验失败";

const WTD_UI_NONE: u32 = 2;
const WTD_REVOKE_NONE: u32 = 0;
const WTD_CHOICE_FILE: u32 = 1;
const WTD_STATEACTION_VERIFY: u32 = 1;
const WTD_STATEACTION_CLOSE: u32 = 2;
const WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT: u32 = 0x0000_0040;
const WTD_CACHE_ONLY_URL_RETRIEVAL: u32 = 0x0000_1000;

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct WinTrustFileInfo {
    cb_struct: u32,
    pcwsz_file_path: *const u16,
    h_file: *mut c_void,
    pg_known_subject: *const Guid,
}

#[repr(C)]
struct WinTrustData {
    cb_struct: u32,
    p_policy_callback_data: *mut c_void,
    p_sip_client_data: *mut c_void,
    dw_ui_choice: u32,
    fdw_revocation_checks: u32,
    dw_union_choice: u32,
    p_file: *mut WinTrustFileInfo,
    dw_state_action: u32,
    h_wvt_state_data: *mut c_void,
    pwsz_url_reference: *mut u16,
    dw_prov_flags: u32,
    dw_ui_context: u32,
    p_signature_settings: *mut c_void,
}

#[repr(C)]
struct CertContext {
    dw_cert_encoding_type: u32,
    pb_cert_encoded: *const u8,
    cb_cert_encoded: u32,
    p_cert_info: *const c_void,
    h_cert_store: *mut c_void,
}

#[repr(C)]
struct CryptProviderCert {
    cb_struct: u32,
    p_cert: *const CertContext,
}

const WINTRUST_ACTION_GENERIC_VERIFY_V2: Guid = Guid {
    data1: 0x00AA_C56B,
    data2: 0xCD44,
    data3: 0x11D0,
    data4: [0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE],
};

#[link(name = "wintrust")]
unsafe extern "system" {
    fn WinVerifyTrust(
        hwnd: *mut c_void,
        pg_action_id: *const Guid,
        p_wvt_data: *mut c_void,
    ) -> i32;
    fn WTHelperProvDataFromStateData(h_state_data: *mut c_void) -> *mut c_void;
    fn WTHelperGetProvSignerFromChain(
        p_prov_data: *mut c_void,
        idx_signer: u32,
        f_counter_signer: i32,
        idx_counter_signer: u32,
    ) -> *mut c_void;
    fn WTHelperGetProvCertFromChain(
        p_sgnr: *mut c_void,
        idx_cert: u32,
    ) -> *const CryptProviderCert;
}

fn verify_authenticode_signer(path: &Path, expected_signer: &str) -> Result<(), String> {
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    let mut file_info = WinTrustFileInfo {
        cb_struct: size_of::<WinTrustFileInfo>() as u32,
        pcwsz_file_path: wide.as_ptr(),
        h_file: null_mut(),
        pg_known_subject: null(),
    };
    let mut data = WinTrustData {
        cb_struct: size_of::<WinTrustData>() as u32,
        p_policy_callback_data: null_mut(),
        p_sip_client_data: null_mut(),
        dw_ui_choice: WTD_UI_NONE,
        fdw_revocation_checks: WTD_REVOKE_NONE,
        dw_union_choice: WTD_CHOICE_FILE,
        p_file: &mut file_info,
        dw_state_action: WTD_STATEACTION_VERIFY,
        h_wvt_state_data: null_mut(),
        pwsz_url_reference: null_mut(),
        dw_prov_flags: WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT | WTD_CACHE_ONLY_URL_RETRIEVAL,
        dw_ui_context: 0,
        p_signature_settings: null_mut(),
    };
    let invalid_hwnd = (-1isize) as *mut c_void;
    let status = unsafe {
        WinVerifyTrust(
            invalid_hwnd,
            &WINTRUST_ACTION_GENERIC_VERIFY_V2,
            &mut data as *mut _ as *mut c_void,
        )
    };
    let mut signer_digest: Option<String> = None;
    if status == 0 && !data.h_wvt_state_data.is_null() {
        unsafe {
            let prov = WTHelperProvDataFromStateData(data.h_wvt_state_data);
            if !prov.is_null() {
                let sgnr = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
                if !sgnr.is_null() {
                    let pcert = WTHelperGetProvCertFromChain(sgnr, 0);
                    if !pcert.is_null() && !(*pcert).p_cert.is_null() {
                        let cert = &*(*pcert).p_cert;
                        if !cert.pb_cert_encoded.is_null() && cert.cb_cert_encoded > 0 {
                            let bytes = std::slice::from_raw_parts(
                                cert.pb_cert_encoded,
                                cert.cb_cert_encoded as usize,
                            );
                            let digest = Sha256::digest(bytes);
                            let hex = b"0123456789abcdef";
                            signer_digest = Some(
                                digest
                                    .iter()
                                    .flat_map(|b| {
                                        [hex[(b >> 4) as usize] as char, hex[(b & 15) as usize] as char]
                                    })
                                    .collect(),
                            );
                        }
                    }
                }
            }
        }
    }
    data.dw_state_action = WTD_STATEACTION_CLOSE;
    unsafe {
        WinVerifyTrust(
            invalid_hwnd,
            &WINTRUST_ACTION_GENERIC_VERIFY_V2,
            &mut data as *mut _ as *mut c_void,
        );
    }
    if status != 0 {
        return Err(VERIFY_FAILED.into());
    }
    match signer_digest {
        Some(actual) if actual.eq_ignore_ascii_case(expected_signer) => Ok(()),
        _ => Err(VERIFY_FAILED.into()),
    }
}

fn appx_publisher_id(publisher: &str) -> String {
    let mut hasher = Sha256::new();
    for unit in publisher.encode_utf16() {
        hasher.update(unit.to_le_bytes());
    }
    let digest = hasher.finalize();
    let mut bits = [0u8; 65];
    for (byte_index, &byte) in digest[..8].iter().enumerate() {
        for bit in 0..8 {
            bits[byte_index * 8 + bit] = (byte >> (7 - bit)) & 1;
        }
    }
    let alphabet = b"0123456789abcdefghjkmnpqrstvwxyz";
    let mut out = String::with_capacity(13);
    for chunk in bits.chunks_exact(5) {
        let index = ((chunk[0] as usize) << 4)
            | ((chunk[1] as usize) << 3)
            | ((chunk[2] as usize) << 2)
            | ((chunk[3] as usize) << 1)
            | (chunk[4] as usize);
        out.push(alphabet[index] as char);
    }
    out
}

fn parse_numeric_version(value: &str) -> Option<(u32, u32, u32, u32)> {
    let mut parts = value.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let build = parts.next().map_or(Ok(0), str::parse).ok()?;
    let revision = parts.next().map_or(Ok(0), str::parse).ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, build, revision))
}

fn decode_xml_entities(input: &str) -> Option<String> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let semi = after.find(';')?;
        let entity = &after[..semi];
        match entity {
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                let code = u32::from_str_radix(&entity[2..], 16).ok()?;
                out.push(char::from_u32(code)?);
            }
            _ if entity.starts_with('#') => {
                let code = entity[1..].parse::<u32>().ok()?;
                out.push(char::from_u32(code)?);
            }
            _ => return None,
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    Some(out)
}

fn strip_xml_comments(xml: &str) -> Option<String> {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        let end = after.find("-->")?;
        rest = &after[end + 3..];
    }
    out.push_str(rest);
    Some(out)
}

fn extract_identity_attribute(tag: &str, name: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    // Skip tag name.
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' && bytes[i] != b'/' {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] == b'>' || bytes[i] == b'/' {
            break;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' && bytes[i] != b'>' {
            i += 1;
        }
        let key = &tag[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            return None;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || (bytes[i] != b'"' && bytes[i] != b'\'') {
            return None;
        }
        let quote = bytes[i];
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let raw_val = &tag[val_start..i];
        i += 1;
        if key == name {
            return decode_xml_entities(raw_val);
        }
    }
    None
}

fn find_identity_tag(manifest: &str) -> Option<String> {
    let upper = manifest.to_ascii_uppercase();
    if upper.contains("<!DOCTYPE") || upper.contains("<!ENTITY") {
        return None;
    }
    let cleaned = strip_xml_comments(manifest)?;
    let mut rest = cleaned.as_str();
    let mut depth = 0usize;
    let mut in_package = false;
    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        let close = after.find('>')?;
        let tag = after[..close].trim();
        rest = &after[close + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(closing) = tag.strip_prefix('/') {
            let _ = closing;
            depth = depth.saturating_sub(1);
            if depth == 0 {
                in_package = false;
            }
            continue;
        }
        let self_closing = tag.ends_with('/');
        let tag_name = tag
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        let local = tag_name.rsplit(':').next().unwrap_or(tag_name);
        if depth == 0 && local == "Package" {
            in_package = true;
        } else if in_package && depth == 1 && local == "Identity" {
            return Some(tag.to_owned());
        }
        if !self_closing {
            depth += 1;
        }
    }
    None
}

fn verify_msix_manifest(
    path: &Path,
    product: &str,
    expected_version: &str,
    expected_arch: &str,
) -> Result<(), String> {
    let (expected_name, expected_publisher_id) = match product {
        "codex" => ("OpenAI.Codex", "2p2nqsd0c76g0"),
        "claude" => ("Claude", "pzs8sxrjxfjjc"),
        _ => return Err(VERIFY_FAILED.into()),
    };
    let file = File::open(path).map_err(|_| VERIFY_FAILED)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| VERIFY_FAILED)?;
    let entry = archive.by_name("AppxManifest.xml").map_err(|_| VERIFY_FAILED)?;
    if entry.size() == 0 || entry.size() > MAX_MANIFEST_BYTES {
        return Err(VERIFY_FAILED.into());
    }
    let mut manifest = String::new();
    entry
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_string(&mut manifest)
        .map_err(|_| VERIFY_FAILED)?;
    if manifest.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(VERIFY_FAILED.into());
    }
    let identity = find_identity_tag(&manifest).ok_or(VERIFY_FAILED)?;
    let name = extract_identity_attribute(&identity, "Name").ok_or(VERIFY_FAILED)?;
    let publisher = extract_identity_attribute(&identity, "Publisher").ok_or(VERIFY_FAILED)?;
    let version = extract_identity_attribute(&identity, "Version").ok_or(VERIFY_FAILED)?;
    let arch =
        extract_identity_attribute(&identity, "ProcessorArchitecture").ok_or(VERIFY_FAILED)?;

    if name != expected_name
        || appx_publisher_id(&publisher) != expected_publisher_id
        || parse_numeric_version(&version) != parse_numeric_version(expected_version)
        || parse_numeric_version(&version).is_none()
        || arch != expected_arch
    {
        return Err(VERIFY_FAILED.into());
    }
    Ok(())
}

fn verify_codex_license(license_path: &Path) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").ok_or("无法找到 Windows 系统目录")?;
    let shell = PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = Command::new(shell);
    command
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", VERIFY_CODEX_LICENSE])
        .env("KORVEXOR_INSTALLER_LICENSE", license_path)
        .creation_flags(0x0800_0000);
    let result = bounded_output(&mut command, Duration::from_secs(30));
    if !result.is_ok_and(|output| output.status.success()) {
        return Err(VERIFY_FAILED.into());
    }
    Ok(())
}

pub(super) fn verify_staged(
    msix_path: &Path,
    license_path: Option<&Path>,
    product: &str,
    arch: &str,
    grant: &InstallerGrant,
) -> Result<(), String> {
    match (product, grant.installer_type.as_str()) {
        ("codex", "zip") => {
            let license = license_path.ok_or(VERIFY_FAILED)?;
            verify_authenticode_signer(msix_path, &grant.signer)?;
            verify_msix_manifest(msix_path, product, &grant.version, arch)?;
            verify_codex_license(license)
        }
        ("claude", "msix") => {
            verify_authenticode_signer(msix_path, &grant.signer)?;
            verify_msix_manifest(msix_path, product, &grant.version, arch)
        }
        _ => Err("此客户端需要完整离线安装包，请联系管理员更新下载目录".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_fixture_msix(manifest: &str) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        {
            let mut writer = zip::ZipWriter::new(&mut file);
            writer
                .start_file(
                    "AppxManifest.xml",
                    zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Deflated),
                )
                .unwrap();
            writer.write_all(manifest.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        file
    }

    #[test]
    fn computes_official_appx_publisher_ids_natively() {
        assert_eq!(
            appx_publisher_id("CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B"),
            "2p2nqsd0c76g0"
        );
        assert_eq!(
            appx_publisher_id(
                "CN=\"Anthropic, PBC\", O=\"Anthropic, PBC\", L=San Francisco, S=California, C=US, SERIALNUMBER=4860621, OID.2.5.4.15=Private Organization, OID.1.3.6.1.4.1.311.60.2.1.2=Delaware, OID.1.3.6.1.4.1.311.60.2.1.3=US"
            ),
            "pzs8sxrjxfjjc"
        );
    }

    #[test]
    fn verifies_msix_manifest_identity_version_arch_and_rejects_xxe() {
        let claude = write_fixture_msix(
            r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
  <Identity Name="Claude" Publisher="CN=&quot;Anthropic, PBC&quot;, O=&quot;Anthropic, PBC&quot;, L=San Francisco, S=California, C=US, SERIALNUMBER=4860621, OID.2.5.4.15=Private Organization, OID.1.3.6.1.4.1.311.60.2.1.2=Delaware, OID.1.3.6.1.4.1.311.60.2.1.3=US" Version="4.16336.0.0" ProcessorArchitecture="x64" />
</Package>"#,
        );
        assert!(verify_msix_manifest(claude.path(), "claude", "4.16336.0.0", "x64").is_ok());
        assert!(verify_msix_manifest(claude.path(), "claude", "4.16336.0", "x64").is_ok());
        assert!(verify_msix_manifest(claude.path(), "claude", "4.16336.0.1", "x64").is_err());
        assert!(verify_msix_manifest(claude.path(), "claude", "4.16336.0.0", "arm64").is_err());
        assert!(verify_msix_manifest(claude.path(), "codex", "4.16336.0.0", "x64").is_err());

        let codex = write_fixture_msix(
            r#"<Package><Identity Name="OpenAI.Codex" Publisher="CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B" Version="26.1201.5006.0" ProcessorArchitecture="x64" /></Package>"#,
        );
        assert!(verify_msix_manifest(codex.path(), "codex", "26.1201.5006.0", "x64").is_ok());

        let xxe = write_fixture_msix(
            r#"<!DOCTYPE Package [<!ENTITY x SYSTEM "file:///missing">]><Package><Identity Name="OpenAI.Codex" Publisher="CN=50BDFD77-8903-4850-9FFE-6E8522F64D5B" Version="26.1201.5006.0" ProcessorArchitecture="x64" /></Package>"#,
        );
        assert!(verify_msix_manifest(xxe.path(), "codex", "26.1201.5006.0", "x64").is_err());
    }

    #[test]
    fn unsigned_file_fails_native_authenticode_check() {
        let unsigned = write_fixture_msix("<Package />");
        assert!(verify_authenticode_signer(unsigned.path(), &"0".repeat(64)).is_err());
    }
}
