use gateway_desktop::installers::{InstallerGrant, verify_installer_bytes};
use std::io::Cursor;

fn grant() -> InstallerGrant {
    InstallerGrant {
        download_url: "https://dl.korvexor.com/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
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
fn renewed_tickets_must_still_describe_the_identical_installer() {
    let original = grant();
    let mut renewed = grant();
    renewed.download_token = "replacement-ticket".into();
    assert!(original.same_artifact(&renewed));
    renewed.size_bytes += 1;
    assert!(!original.same_artifact(&renewed));
    renewed = grant();
    renewed.signer = "f".repeat(64);
    assert!(!original.same_artifact(&renewed));
    renewed = grant();
    renewed.version = "2.0.0".into();
    assert!(!original.same_artifact(&renewed));
}

#[test]
fn grants_reject_unsupported_routes_and_local_paths() {
    for url in [
        "http://dl.korvexor.com/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "https://downloads.example.test/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "https://korvexor.com.evil.test/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "https://dl.korvexor.com:8443/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "https://dl.korvexor.com@elsewhere.test/v1/installers",
        "https://dl.korvexor.com/other",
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

    // macOS grants must match pinned official TeamID and CFBundleIdentifier.
    let mut mac_claude = grant();
    mac_claude.download_url = mac_claude
        .download_url
        .replace("/windows/x64/", "/macos/arm64/");
    mac_claude.filename = "Claude.dmg".into();
    mac_claude.installer_type = "dmg".into();
    mac_claude.signer = "Q6L2SF6YDW".into();
    mac_claude.bundle_id = Some("com.anthropic.claudefordesktop".into());
    assert!(mac_claude.validate("claude", "macos", "arm64").is_ok());

    mac_claude.signer = "AAAAAAAAAA".into();
    assert!(mac_claude.validate("claude", "macos", "arm64").is_err());
    mac_claude.signer = "Q6L2SF6YDW".into();
    mac_claude.bundle_id = Some("com.evil.fake".into());
    assert!(mac_claude.validate("claude", "macos", "arm64").is_err());

    let mut mac_codex = grant();
    mac_codex.download_url = mac_codex
        .download_url
        .replace("/claude/windows/x64/", "/codex/macos/arm64/");
    mac_codex.filename = "Codex.dmg".into();
    mac_codex.installer_type = "dmg".into();
    mac_codex.signer = "2DC432GLL2".into();
    mac_codex.bundle_id = Some("com.openai.codex".into());
    assert!(mac_codex.validate("codex", "macos", "arm64").is_ok());
    mac_codex.bundle_id = Some("com.openai.chat".into());
    assert!(mac_codex.validate("codex", "macos", "arm64").is_ok());
    mac_codex.signer = "Q6L2SF6YDW".into();
    assert!(mac_codex.validate("codex", "macos", "arm64").is_err());
}

#[test]
fn licensed_codex_bundle_is_restricted_to_its_official_windows_identity() {
    let mut bundle = grant();
    bundle.download_url = bundle.download_url.replace("/claude/", "/codex/");
    bundle.filename = "Codex-windows-x64.zip".into();
    bundle.installer_type = "zip".into();
    bundle.bundle_id = Some("OpenAI.Codex_2p2nqsd0c76g0".into());
    assert!(bundle.validate("codex", "windows", "x64").is_ok());
    bundle.bundle_id = Some("another.product".into());
    assert!(bundle.validate("codex", "windows", "x64").is_err());
    bundle.bundle_id = None;
    assert!(bundle.validate("codex", "windows", "x64").is_err());
}

#[test]
fn codex_bundle_extracts_only_two_fixed_files_without_overwriting_existing_data() {
    use gateway_desktop::installers::extract_codex_bundle;
    use std::io::Write;
    fn archive(names: &[&str]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            writer
                .start_file(
                    *name,
                    zip::write::SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Stored),
                )
                .unwrap();
            writer.write_all(b"fixture").unwrap();
        }
        writer.finish().unwrap().into_inner()
    }
    let good = archive(&["application.msix", "license.xml"]);
    let directory = tempfile::tempdir().unwrap();
    let (package, license) = extract_codex_bundle(Cursor::new(&good), directory.path()).unwrap();
    assert_eq!(std::fs::read(package).unwrap(), b"fixture");
    assert_eq!(std::fs::read(license).unwrap(), b"fixture");
    assert!(extract_codex_bundle(Cursor::new(&good), directory.path()).is_err());
    for names in [
        vec!["../application.msix", "license.xml"],
        vec!["application.msix"],
        vec!["application.msix", "license.xml", "run.cmd"],
        vec!["application.msix", "unexpected.xml"],
    ] {
        let fresh = tempfile::tempdir().unwrap();
        assert!(extract_codex_bundle(Cursor::new(archive(&names)), fresh.path()).is_err());
    }
}

#[test]
fn a_missing_installer_or_download_permission_has_an_official_fallback() {
    use gateway_desktop::installers::installer_authorization_failure;

    assert!(installer_authorization_failure(404).contains("官方下载"));
    assert!(installer_authorization_failure(503).contains("下载服务尚未就绪"));
    assert!(installer_authorization_failure(403).contains("下载权限"));
    assert!(installer_authorization_failure(403).contains("额度"));
    assert!(installer_authorization_failure(402).contains("额度"));
    assert!(installer_authorization_failure(401).contains("重新登录"));
    assert!(installer_authorization_failure(502).contains("下载服务连接失败"));
}

#[test]
fn authorize_with_single_refresh_retries_once_on_401_and_skips_on_other_errors() {
    use gateway_desktop::installers::authorize_with_single_refresh;

    // 1. Stale key gets 401 -> refresh yields new key -> retry succeeds
    let mut seen_keys = Vec::new();
    let mut refresh_calls = 0usize;
    let (grant, active_key) = authorize_with_single_refresh(
        "kvx_stale",
        |key| {
            seen_keys.push(key.to_owned());
            if key == "kvx_stale" {
                Err((Some(401), "unauthorized".into()))
            } else {
                Ok("ok-grant")
            }
        },
        || {
            refresh_calls += 1;
            Ok(Some("kvx_fresh".into()))
        },
    )
    .expect("retry with fresh key should succeed");
    assert_eq!(grant, "ok-grant");
    assert_eq!(active_key, "kvx_fresh");
    assert_eq!(seen_keys, vec!["kvx_stale", "kvx_fresh"]);
    assert_eq!(refresh_calls, 1);

    // 2. Signed out (refresh returns Ok(None)) -> returns original 401 error
    let err = authorize_with_single_refresh::<(), _, _>(
        "kvx_stale",
        |_| Err((Some(401), "orig-401".into())),
        || Ok(None),
    )
    .expect_err("should fail when signed out");
    assert_eq!(err, "orig-401");

    // 3. Refresh fails (e.g. session expired) -> propagates refresh error
    let err = authorize_with_single_refresh::<(), _, _>(
        "kvx_stale",
        |_| Err((Some(401), "orig-401".into())),
        || Err("登录状态已过期，请重新登录".into()),
    )
    .expect_err("should propagate refresh error");
    assert_eq!(err, "登录状态已过期，请重新登录");

    // 4. Retry STILL returns 401 -> fails without looping
    let mut auth_calls = 0usize;
    let mut refresh_calls = 0usize;
    let err = authorize_with_single_refresh::<(), _, _>(
        "kvx_stale",
        |_| {
            auth_calls += 1;
            Err((Some(401), "still-401".into()))
        },
        || {
            refresh_calls += 1;
            Ok(Some("kvx_fresh".into()))
        },
    )
    .expect_err("second 401 must fail");
    assert_eq!(err, "still-401");
    assert_eq!(auth_calls, 2);
    assert_eq!(refresh_calls, 1);

    // 5. Non-401 (e.g. 402/403) does not trigger refresh
    let mut refresh_calls = 0usize;
    let err = authorize_with_single_refresh::<(), _, _>(
        "kvx_ok",
        |_| Err((Some(402), "no-quota".into())),
        || {
            refresh_calls += 1;
            Ok(Some("kvx_fresh".into()))
        },
    )
    .expect_err("402 must fail immediately");
    assert_eq!(err, "no-quota");
    assert_eq!(refresh_calls, 0);
}

#[test]
fn verified_downloads_survive_app_shutdown_and_never_publish_corrupt_content() {
    use gateway_desktop::installers::save_verified_installer;
    let downloads = tempfile::tempdir().unwrap();
    let expected = grant();
    assert!(save_verified_installer(Cursor::new(b"bad"), &expected, downloads.path()).is_err());
    assert!(std::fs::read_dir(downloads.path()).unwrap().next().is_none());
    let saved = save_verified_installer(Cursor::new(b"abc"), &expected, downloads.path()).unwrap();
    let directory = saved.directory.clone();
    drop(saved);
    assert_eq!(
        std::fs::read(directory.join("Claude.msix")).unwrap(),
        b"abc"
    );
    let receipt = std::fs::read_to_string(directory.join("download.json")).unwrap();
    assert!(!receipt.contains(&expected.download_token));
    assert!(!receipt.contains("downloadToken"));
    let another =
        save_verified_installer(Cursor::new(b"abc"), &expected, downloads.path()).unwrap();
    assert_ne!(directory, another.directory);
    assert!(directory.join("Claude.msix").exists());
}
