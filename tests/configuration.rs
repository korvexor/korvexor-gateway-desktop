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
    assert_eq!(models[0]["name"], "korvexor/claude-auto");
    assert_eq!(models[0]["labelOverride"], "Auto");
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
fn codex_restore_keeps_a_later_manual_model_change() {
    let dir = tempdir().unwrap();
    let helper = dir.path().join("credential");
    let config = dir.path().join("config.toml");
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
    let manual = fs::read_to_string(&config)
        .unwrap()
        .replace("gpt-5.4", "manual");
    fs::write(&config, &manual).unwrap();
    restore_codex(dir.path()).unwrap();
    assert_eq!(fs::read_to_string(&config).unwrap(), "model = \"manual\"\n");
}

#[test]
fn codex_reapply_merges_owned_provider_and_rebinds_helper_without_replacing_restore_point() {
    let dir = tempdir().unwrap();
    let config = dir.path().join("config.toml");
    let helper = dir.path().join("original-helper");
    let relocated = dir.path().join("relocated-helper");
    fs::write(
        &config,
        "model = \"initial\"\nmodel_provider = \"openai\"\n",
    )
    .unwrap();
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();

    let mut edited = fs::read_to_string(&config)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    edited["model"] = toml_edit::value("user-model");
    edited["model_provider"] = toml_edit::value("user-provider");
    edited["features"]["work"] = toml_edit::value(true);
    let provider = &mut edited["model_providers"]["korvexor"];
    provider["base_url"] = toml_edit::value("https://example.com/v1");
    provider["name"] = toml_edit::value("Customized");
    provider["request_max_retries"] = toml_edit::value(7);
    provider["auth"]["timeout_ms"] = toml_edit::value(12_000);
    fs::write(&config, edited.to_string()).unwrap();

    apply_codex(dir.path(), GATEWAY, "korvexor/auto", &relocated).unwrap();
    let mut merged = fs::read_to_string(&config)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    assert_eq!(merged["model"].as_str(), Some("korvexor/auto"));
    assert_eq!(merged["model_provider"].as_str(), Some("korvexor"));
    assert_eq!(merged["features"]["work"].as_bool(), Some(true));
    let provider = &merged["model_providers"]["korvexor"];
    assert_eq!(
        provider["base_url"].as_str(),
        Some("https://api.korvexor.cn/v1")
    );
    assert_eq!(provider["name"].as_str(), Some("Customized"));
    assert_eq!(provider["request_max_retries"].as_integer(), Some(7));
    assert_eq!(provider["auth"]["command"].as_str(), relocated.to_str());
    assert_eq!(provider["auth"]["timeout_ms"].as_integer(), Some(12_000));

    assert!(restore_codex(dir.path()).is_err());
    merged["model_providers"]["korvexor"]["auth"]
        .as_table_mut()
        .unwrap()
        .remove("timeout_ms");
    fs::write(&config, merged.to_string()).unwrap();
    restore_codex(dir.path()).unwrap();
    let restored = fs::read_to_string(config)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    assert_eq!(restored["model"].as_str(), Some("initial"));
    assert_eq!(restored["model_provider"].as_str(), Some("openai"));
    assert_eq!(restored["features"]["work"].as_bool(), Some(true));
    let provider = &restored["model_providers"]["korvexor"];
    assert_eq!(provider["name"].as_str(), Some("Customized"));
    assert_eq!(provider["request_max_retries"].as_integer(), Some(7));
    assert!(provider.get("auth").is_none());
}

#[test]
fn codex_reapply_preserves_an_incompatible_custom_auth_setting() {
    let dir = tempdir().unwrap();
    let helper = dir.path().join("credential");
    let config = dir.path().join("config.toml");
    let journal = dir.path().join(".korvexor-desktop.json");
    apply_codex(dir.path(), GATEWAY, "gpt-5.4", &helper).unwrap();
    let before = fs::read(&journal).unwrap();
    let mut edited = fs::read_to_string(&config)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    edited["model_providers"]["korvexor"]["env_key"] = toml_edit::value("USER_AUTH");
    fs::write(&config, edited.to_string()).unwrap();
    assert!(apply_codex(dir.path(), GATEWAY, "korvexor/auto", &helper).is_err());
    assert_eq!(fs::read_to_string(config).unwrap(), edited.to_string());
    assert_eq!(fs::read(journal).unwrap(), before);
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
    assert_eq!(data["inferenceModels"][0]["name"], "korvexor/claude-auto");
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
