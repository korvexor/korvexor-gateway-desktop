use gateway_desktop::configuration::{
    apply_codex, claude_policy_values, claude_profile, restore_codex,
};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

const GATEWAY: &str = "https://api.korvexor.cn";

#[test]
fn windows_claude_policy_uses_only_non_secret_registry_values() {
    let policy = claude_policy_values(GATEWAY, Path::new("C:/Tools/Gateway.exe"));
    assert_eq!(policy.get("deploymentMode").map(String::as_str), Some("3p"));
    assert_eq!(policy["inferenceGatewayBaseUrl"], GATEWAY);
    assert_eq!(
        policy["inferenceCredentialHelperArgs"],
        r#"["--credential","claude"]"#
    );
    assert_eq!(policy["inferenceCredentialHelper"], "C:/Tools/Gateway.exe");
    assert!(!policy.contains_key("inferenceGatewayApiKey"));
}

#[test]
fn codex_apply_and_restore_preserve_unrelated_changes() {
    let dir = tempdir().unwrap();
    let config = dir.path().join("config.toml");
    fs::write(
        &config,
        "# original\nmodel = \"old\"\n[features]\nwork = false\n",
    )
    .unwrap();
    let helper = dir.path().join("credential");
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
    let applied = fs::read_to_string(&config).unwrap();
    assert!(applied.contains("https://api.korvexor.cn/v1"));
    assert!(applied.contains(r#"model_provider = "korvexor""#));
    assert!(applied.contains(r#"wire_api = "responses""#));
    assert!(applied.contains("# original"));
    fs::write(&config, applied.replace("work = false", "work = true")).unwrap();
    restore_codex(dir.path()).unwrap();
    assert_eq!(
        fs::read_to_string(config).unwrap(),
        "# original\nmodel = \"old\"\n[features]\nwork = true\n"
    );
}

#[test]
fn codex_restore_refuses_conflicting_manual_edit() {
    let dir = tempdir().unwrap();
    let helper = dir.path().join("credential");
    let config = dir.path().join("config.toml");
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
    let manual = fs::read_to_string(&config)
        .unwrap()
        .replace("gpt-5.4", "manual");
    fs::write(&config, &manual).unwrap();
    assert!(restore_codex(dir.path()).is_err());
    assert_eq!(fs::read_to_string(&config).unwrap(), manual);
}

#[test]
fn codex_restore_removes_only_a_file_created_for_gateway() {
    let dir = tempdir().unwrap();
    let helper = dir.path().join("credential");
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
    restore_codex(dir.path()).unwrap();
    assert!(!dir.path().join("config.toml").exists());
}

#[test]
fn codex_refuses_to_overwrite_an_existing_korvexor_provider() {
    let dir = tempdir().unwrap();
    let config = dir.path().join("config.toml");
    let original = "[model_providers.korvexor]\nname = \"Existing\"\n";
    fs::write(&config, original).unwrap();
    let helper = dir.path().join("credential");
    assert!(apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).is_err());
    assert_eq!(fs::read_to_string(config).unwrap(), original);
}

#[test]
fn claude_profile_references_helper_and_gateway_root() {
    let profile = claude_profile(GATEWAY, Path::new("/test/credential"));
    let data: serde_json::Value = serde_json::from_str(&profile).unwrap();
    assert_eq!(data["inferenceCredentialKind"], "helper-script");
    assert_eq!(data["inferenceGatewayBaseUrl"], GATEWAY);
    assert_eq!(data["inferenceGatewayAuthScheme"], "bearer");
    assert_eq!(data["inferenceCredentialHelper"], "/test/credential");
    assert_eq!(
        data["inferenceCustomHeaders"]["X-Korvexor-Protocol"],
        "anthropic"
    );
    assert!(data.get("inferenceGatewayApiKey").is_none());
}
