use gateway_desktop::gateway::{GATEWAY_ROOT, Protocol, choose_model, validate_key};

#[test]
fn gateway_key_validation_accepts_a_trimmed_ascii_token() {
    assert!(validate_key("kvx_live_example123").is_ok());
    for key in ["", "  ", "a b", "key\nheader", "中文"] {
        assert!(validate_key(key).is_err());
    }
    assert_eq!(GATEWAY_ROOT, "https://api.korvexor.cn");
}

#[test]
fn response_model_uses_a_recognized_id_instead_of_a_bare_auto_alias() {
    assert_eq!(
        choose_model(Protocol::Responses, &["korvexor/auto", "korvexor/gpt-5.4"]).unwrap(),
        "gpt-5.4"
    );
    assert!(choose_model(Protocol::Responses, &["korvexor/auto", "deepseek-chat"]).is_err());
}

#[test]
fn claude_validation_requires_a_claude_model() {
    assert_eq!(
        choose_model(Protocol::Messages, &["korvexor/auto", "claude-sonnet-4-6"]).unwrap(),
        "claude-sonnet-4-6"
    );
    assert!(choose_model(Protocol::Messages, &["korvexor/auto"]).is_err());
}
