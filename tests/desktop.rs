use gateway_desktop::desktop::{Client, Desktop};

#[test]
fn sandbox_exercises_codex_apply_and_restore() {
    let mut desktop = Desktop::sandbox().unwrap();
    let applied = desktop.apply(Client::Codex, "example-key").unwrap();
    assert_eq!(applied.state, "simulated");
    assert_eq!(
        desktop.status().clients[0].model.as_deref(),
        Some("korvexor/auto")
    );
    let restored = desktop.restore(Client::Codex).unwrap();
    assert_eq!(restored.state, "restored");
}

#[test]
fn claude_restore_waits_for_confirmation_before_removing_the_profile() {
    let mut desktop = Desktop::sandbox().unwrap();
    let result = desktop.apply(Client::Claude, "example-key").unwrap();
    assert_eq!(result.state, "import");
    let path = std::path::PathBuf::from(result.profile_path.unwrap());
    let contents = std::fs::read_to_string(&path).unwrap();
    assert!(!contents.contains("example-key"));
    assert_eq!(
        desktop.status().clients[1].configuration_state,
        "import_pending"
    );
    desktop.confirm_manual_import(Client::Claude).unwrap();
    assert_eq!(
        desktop.status().clients[1].configuration_state,
        "configured"
    );
    let restore = desktop.restore(Client::Claude).unwrap();
    assert_eq!(restore.state, "restore_confirmation");
    assert!(path.exists());
    assert_eq!(
        desktop.download_key(Client::Claude, None).unwrap(),
        "example-key"
    );
    desktop.confirm_manual_restore(Client::Claude).unwrap();
    assert!(!path.exists());
    assert!(desktop.download_key(Client::Claude, None).is_err());
}

#[test]
fn sandbox_key_is_never_accepted_for_an_empty_value() {
    let mut desktop = Desktop::sandbox().unwrap();
    assert!(desktop.apply(Client::Codex, "  ").is_err());
    assert!(desktop.apply_using_saved_key(Client::Codex).is_err());
}

#[test]
fn key_check_and_rotation_keep_configuration_and_pass_only_redacted_status() {
    let mut desktop = Desktop::sandbox().unwrap();
    desktop.apply(Client::Codex, "original-key-7852").unwrap();
    desktop.test_key(Client::Codex).unwrap();
    assert!(desktop.update_key(Client::Codex, "invalid key").is_err());
    assert_eq!(
        desktop.download_key(Client::Codex, None).unwrap(),
        "original-key-7852"
    );
    desktop
        .update_key(Client::Codex, "replacement-key-3927")
        .unwrap();
    let status = serde_json::to_value(desktop.status()).unwrap();
    let codex = &status["clients"][0];
    assert_eq!(codex["configuration_state"], "configured");
    assert_eq!(codex["restart_state"], "pending");
    assert_eq!(codex["key_validation"], "verified");
    assert_eq!(codex["authentication"], "accepted");
    assert_eq!(codex["model"], "korvexor/auto");
    assert!(codex["key_verified_at"].as_u64().is_some());
    assert!(!status.to_string().contains("replacement-key-3927"));
    assert_eq!(
        desktop.download_key(Client::Codex, Some("  ")).unwrap(),
        "replacement-key-3927"
    );
    assert_eq!(
        desktop
            .download_key(Client::Codex, Some(" supplied-key "))
            .unwrap(),
        "supplied-key"
    );
}
