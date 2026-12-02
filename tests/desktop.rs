use gateway_desktop::desktop::{Client, Desktop};

#[test]
fn sandbox_exercises_codex_apply_and_restore() {
    let mut desktop = Desktop::sandbox().unwrap();
    let applied = desktop.apply(Client::Codex, "example-key").unwrap();
    assert_eq!(applied.state, "simulated");
    let restored = desktop.restore(Client::Codex).unwrap();
    assert_eq!(restored.state, "restored");
}

#[test]
fn claude_import_file_excludes_the_key_and_is_removed_after_restore() {
    let mut desktop = Desktop::sandbox().unwrap();
    let result = desktop.apply(Client::Claude, "example-key").unwrap();
    assert_eq!(result.state, "import");
    let path = std::path::PathBuf::from(result.profile_path.unwrap());
    let contents = std::fs::read_to_string(&path).unwrap();
    assert!(!contents.contains("example-key"));
    desktop.restore(Client::Claude).unwrap();
    assert!(!path.exists());
}

#[test]
fn sandbox_key_is_never_accepted_for_an_empty_value() {
    let mut desktop = Desktop::sandbox().unwrap();
    assert!(desktop.apply(Client::Codex, "  ").is_err());
}
