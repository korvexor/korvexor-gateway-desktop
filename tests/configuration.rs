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
    let models: serde_json::Value = serde_json::from_str(&policy["inferenceModels"]).unwrap();
    assert_eq!(models[0]["name"], "korvexor/auto");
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
    assert!(apply_codex(dir.path(), GATEWAY, "korvexor/auto", &helper).is_err());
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
    assert_eq!(data["inferenceModels"][0]["name"], "korvexor/auto");
    assert!(data.get("inferenceGatewayApiKey").is_none());
}

#[test]
fn codex_switches_a_managed_fixed_model_to_auto_and_keeps_the_original() {
    let dir = tempdir().unwrap();
    let helper = dir.path().join("credential");
    let config = dir.path().join("config.toml");
    let original = "model = \"custom\"\nmodel_provider = \"openai\"\n[features]\nwork = false\n";
    fs::write(&config, original).unwrap();
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
    apply_codex(dir.path(), GATEWAY, "korvexor/auto", &helper).unwrap();
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains(r#"model = "korvexor/auto""#)
    );
    restore_codex(dir.path()).unwrap();
    assert_eq!(fs::read_to_string(config).unwrap(), original);
}

#[test]
fn codex_recovers_interrupted_auto_migration_before_or_after_replacing_config() {
    for model_written in [false, true] {
        let dir = tempdir().unwrap();
        let helper = dir.path().join("credential");
        let config = dir.path().join("config.toml");
        let path = dir.path().join(".korvexor-desktop.json");
        fs::write(&config, "model = \"original\"\n").unwrap();
        apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
        let mut journal: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        journal["pending_model"] = "korvexor/auto".into();
        fs::write(&path, journal.to_string()).unwrap();
        if model_written {
            let applied = fs::read_to_string(&config)
                .unwrap()
                .replace("gpt-5.4", "korvexor/auto");
            fs::write(&config, applied).unwrap();
        }

        apply_codex(dir.path(), GATEWAY, "korvexor/auto", &helper).unwrap();
        let journal: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert!(journal.get("pending_model").is_none());
        restore_codex(dir.path()).unwrap();
        assert_eq!(
            fs::read_to_string(config).unwrap(),
            "model = \"original\"\n"
        );
    }
}
