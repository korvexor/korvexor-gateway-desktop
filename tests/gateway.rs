use gateway_desktop::gateway::{GATEWAY_ROOT, Protocol, choose_model, validate_key};

#[test]
fn catalog_report_distinguishes_rejected_key_from_authenticated_model_scope() {
    use gateway_desktop::gateway::evaluate_model_catalog;

    let rejected = evaluate_model_catalog(Protocol::Responses, None, 401, b"");
    assert_eq!(rejected.authentication, "rejected");
    assert_eq!(rejected.state, "rejected");
    let unavailable = evaluate_model_catalog(
        Protocol::Responses,
        Some("gpt-5.4"),
        200,
        br#"{"data":[{"id":"gpt-6-sol"}]}"#,
    );
    assert_eq!(unavailable.authentication, "accepted");
    assert_eq!(unavailable.state, "model_unavailable");
    assert!(unavailable.model.is_none());
    let verified = evaluate_model_catalog(
        Protocol::Responses,
        Some("gpt-5.4"),
        200,
        br#"{"data":[{"id":"gpt-6-sol"},{"id":"korvexor/gpt-5.4"}]}"#,
    );
    assert_eq!(verified.model.as_deref(), Some("gpt-5.4"));
    assert_eq!(verified.state, "verified");
}

#[test]
fn gateway_key_validation_accepts_a_trimmed_ascii_token() {
    assert!(validate_key("kvx_live_example123").is_ok());
    for key in ["", "  ", "a b", "key\nheader", "中文"] {
        assert!(validate_key(key).is_err());
    }
    assert_eq!(GATEWAY_ROOT, "https://api.korvexor.cn");
}

#[test]
fn response_model_uses_the_gateway_auto_alias_even_with_named_models_available() {
    assert_eq!(
        choose_model(Protocol::Responses, &["korvexor/auto", "korvexor/gpt-5.4"]).unwrap(),
        "korvexor/auto"
    );
    assert!(choose_model(Protocol::Responses, &["korvexor/gpt-5.4", "auto"]).is_err());
}

#[test]
fn messages_accepts_the_auto_alias_from_the_gateway_catalog() {
    assert_eq!(
        choose_model(Protocol::Messages, &["korvexor/auto", "claude-sonnet-4-6"]).unwrap(),
        "korvexor/claude-auto"
    );
    assert!(choose_model(Protocol::Messages, &["claude-sonnet-4-6"]).is_err());
    let verified = gateway_desktop::gateway::evaluate_model_catalog(
        Protocol::Messages,
        Some("korvexor/claude-auto"),
        200,
        br#"{"data":[{"id":"korvexor/auto"}]}"#,
    );
    assert_eq!(verified.model.as_deref(), Some("korvexor/claude-auto"));
    assert_eq!(verified.state, "verified");
}
#[test]
fn chat_completions_accepts_auto_and_validates_choice_text() {
    use gateway_desktop::gateway::evaluate_inference;

    assert_eq!(
        choose_model(
            Protocol::ChatCompletions,
            &["korvexor/auto", "korvexor/gpt-5.4"]
        )
        .unwrap(),
        "korvexor/auto"
    );
    assert!(
        evaluate_inference(
            Protocol::ChatCompletions,
            200,
            br#"{"choices":[{"message":{"role":"assistant","content":"OK"}}]}"#
        )
        .is_ok()
    );
    assert!(
        evaluate_inference(
            Protocol::ChatCompletions,
            200,
            br#"{"choices":[{"message":{"role":"assistant","content":""}}]}"#
        )
        .is_err()
    );
    assert!(
        evaluate_inference(Protocol::ChatCompletions, 402, b"{}")
            .unwrap_err()
            .contains("402")
    );
}
#[test]
fn an_inference_check_requires_a_protocol_specific_model_reply() {
    use gateway_desktop::gateway::evaluate_inference;
    assert!(evaluate_inference(Protocol::Responses, 200,
        br#"{"object":"response","status":"completed","output":[{"type":"message","content":[{"type":"output_text","text":"OK"}]}]}"#).is_ok());
    assert!(
        evaluate_inference(
            Protocol::Messages,
            200,
            br#"{"type":"message","content":[{"type":"text","text":"OK"}]}"#
        )
        .is_ok()
    );
    assert!(evaluate_inference(Protocol::Responses, 200, br#"{"data":[]}"#).is_err());
    assert!(evaluate_inference(Protocol::Messages, 401, b"NO_SECRET").is_err());
}

#[test]
fn inference_probe_requests_allocate_reasoning_headroom_for_messages_and_chat() {
    use gateway_desktop::gateway::build_inference_probe_request;

    let (resp_path, resp_body) =
        build_inference_probe_request(Protocol::Responses, "korvexor/auto");
    assert_eq!(resp_path, "/v1/responses");
    assert_eq!(resp_body["max_output_tokens"], 128);
    assert_eq!(resp_body["store"], false);
    assert_eq!(
        resp_body["input"],
        serde_json::json!([{
            "type": "message",
            "role": "user",
            "content": [{
                "type": "input_text",
                "text": "Reply with OK.",
            }],
        }])
    );

    let (msg_path, msg_body) =
        build_inference_probe_request(Protocol::Messages, "korvexor/claude-auto");
    assert_eq!(msg_path, "/v1/messages");
    assert_eq!(msg_body["max_tokens"], 128);

    let (chat_path, chat_body) =
        build_inference_probe_request(Protocol::ChatCompletions, "korvexor/auto");
    assert_eq!(chat_path, "/v1/chat/completions");
    assert_eq!(chat_body["max_tokens"], 128);
    assert_eq!(chat_body["stream"], false);
}

#[test]
fn evaluate_inference_surfaces_sanitized_truncated_json_error_details() {
    use gateway_desktop::gateway::evaluate_inference;

    let err = evaluate_inference(
        Protocol::Responses,
        400,
        br#"{"error":{"code":"invalid_request_error","message":"Unsupported\nparameter:\t max_tokens"}}"#,
    )
    .unwrap_err();
    assert!(err.contains("HTTP 400"), "got: {err}");
    assert!(
        err.contains("invalid_request_error: Unsupported parameter: max_tokens"),
        "got: {err}"
    );
    assert!(!err.contains('\n') && !err.contains('\t'));

    let long_msg = "x".repeat(300);
    let long_body = serde_json::json!({
        "error": {
            "code": "bad_request",
            "message": long_msg,
        }
    })
    .to_string();
    let truncated = evaluate_inference(Protocol::Responses, 400, long_body.as_bytes()).unwrap_err();
    let detail = truncated.split('：').nth(1).expect("detail separator");
    assert!(
        detail.chars().count() <= 160,
        "detail length {} exceeded 160: {detail}",
        detail.chars().count()
    );
    assert!(detail.ends_with('…'));

    // Non-JSON raw bodies must not leak into error strings.
    let raw_err = evaluate_inference(Protocol::Messages, 401, b"NO_SECRET").unwrap_err();
    assert!(!raw_err.contains("NO_SECRET"));
}
