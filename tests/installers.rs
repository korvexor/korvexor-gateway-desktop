use gateway_desktop::installers::{InstallerGrant, verify_installer_bytes};
use std::io::Cursor;

fn grant() -> InstallerGrant {
    InstallerGrant {
        download_url: "https://downloads.example.test/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        download_token: "test-ticket-not-a-secret".into(),
        filename: "Claude.msix".into(),
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        size_bytes: 3,
        installer_type: "msix".into(),
        signer: "0123456789abcdef".repeat(4),
        version: "1.2.3".into(),
        bundle_id: None,
    }
}

#[test]
fn a_grant_is_bound_to_the_requested_platform_and_artifact() {
    let good = grant();
    assert!(good.validate("claude", "windows", "x64").is_ok());
    assert!(good.validate("codex", "windows", "x64").is_err());
    assert!(good.validate("claude", "macos", "x64").is_err());
    assert!(good.validate("claude", "windows", "arm64").is_err());
}

#[test]
fn grants_reject_unsupported_routes_and_local_paths() {
    for url in [
        "http://downloads.example.test/v1/installers",
        "https://downloads.example.test@elsewhere.test/v1/installers",
        "https://downloads.example.test/other",
    ] {
        let mut suspect = grant();
        suspect.download_url = url.into();
        assert!(suspect.validate("claude", "windows", "x64").is_err());
    }
    let mut suspect = grant();
    suspect.filename = "../Claude.msix".into();
    assert!(suspect.validate("claude", "windows", "x64").is_err());
}

#[test]
fn installation_requires_exact_length_and_digest() {
    let expected = grant();
    assert!(verify_installer_bytes(Cursor::new(b"abc"), &expected).is_ok());
    assert!(verify_installer_bytes(Cursor::new(b"ab"), &expected).is_err());
    assert!(verify_installer_bytes(Cursor::new(b"abcd"), &expected).is_err());
    assert!(verify_installer_bytes(Cursor::new(b"bad"), &expected).is_err());
}

#[test]
fn grants_require_a_valid_platform_identity_and_matching_file_type() {
    let mut suspect = grant();
    suspect.signer = "Microsoft".into();
    assert!(suspect.validate("claude", "windows", "x64").is_err());
    let mut suspect = grant();
    suspect.filename = "Claude.exe".into();
    assert!(suspect.validate("claude", "windows", "x64").is_err());
}

#[test]
fn a_missing_installer_or_download_permission_has_an_official_fallback() {
    use gateway_desktop::installers::installer_authorization_failure;

    assert!(installer_authorization_failure(404).contains("官方下载"));
    assert!(installer_authorization_failure(503).contains("官方下载"));
    assert!(installer_authorization_failure(403).contains("未获得下载授权"));
}
