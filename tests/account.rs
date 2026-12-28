use gateway_desktop::account::{
    ACCOUNTS_ROOT, AccountBackend, AccountService, AccountSession, AccountSummary, AuthOrigin,
    KeyCreateFetch, MemorySessionStore, OidcTokenFetch, ParsedLogin, ParsedRedeem, ParsedRegister,
    RedeemFetch, RefreshFetch, ResendResponse, SandboxAccountService, SessionStore, SummaryFetch,
    validate_external_url,
};
use gateway_desktop::desktop::{Client, Desktop};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct MockState {
    summary_responses: VecDeque<Result<SummaryFetch, String>>,
    refresh_responses: VecDeque<Result<RefreshFetch, String>>,
    oidc_refresh_responses: VecDeque<Result<OidcTokenFetch, String>>,
    oidc_exchange_responses: VecDeque<Result<OidcTokenFetch, String>>,
    userinfo_emails: VecDeque<Result<Option<String>, String>>,
    redeem_responses: VecDeque<Result<RedeemFetch, String>>,
    key_create_responses: VecDeque<Result<KeyCreateFetch, String>>,
    register_responses: VecDeque<Result<ParsedRegister, String>>,
    login_responses: VecDeque<Result<ParsedLogin, String>>,
    verify_responses: VecDeque<Result<AccountSession, String>>,
    resend_responses: VecDeque<Result<ResendResponse, String>>,
    summary_tokens: Vec<String>,
    refresh_tokens: Vec<String>,
    oidc_refresh_tokens: Vec<String>,
    redeem_calls: Vec<(String, String)>,
    key_create_calls: Vec<(String, String)>,
}

#[derive(Clone, Default)]
struct MockBackend(Arc<Mutex<MockState>>);

impl MockBackend {
    fn state(&self) -> std::sync::MutexGuard<'_, MockState> {
        self.0.lock().unwrap()
    }
}

impl AccountBackend for MockBackend {
    fn register_personal(&self, _email: &str, _password: &str) -> Result<ParsedRegister, String> {
        self.state()
            .register_responses
            .pop_front()
            .expect("unexpected register_personal call")
    }

    fn verify_email(&self, _email: &str, _code: &str) -> Result<AccountSession, String> {
        self.state()
            .verify_responses
            .pop_front()
            .expect("unexpected verify_email call")
    }

    fn resend_code(&self, _email: &str) -> Result<ResendResponse, String> {
        self.state()
            .resend_responses
            .pop_front()
            .expect("unexpected resend_code call")
    }

    fn login(&self, _email: &str, _password: &str) -> Result<ParsedLogin, String> {
        self.state()
            .login_responses
            .pop_front()
            .expect("unexpected login call")
    }

    fn refresh(&self, _email: &str, refresh_token: &str) -> Result<RefreshFetch, String> {
        let mut state = self.state();
        state.refresh_tokens.push(refresh_token.to_owned());
        state
            .refresh_responses
            .pop_front()
            .expect("unexpected refresh call")
    }

    fn refresh_oidc(&self, refresh_token: &str) -> Result<OidcTokenFetch, String> {
        let mut state = self.state();
        state.oidc_refresh_tokens.push(refresh_token.to_owned());
        state
            .oidc_refresh_responses
            .pop_front()
            .expect("unexpected refresh_oidc call")
    }

    fn exchange_oidc_code(
        &self,
        _code: &str,
        _redirect_uri: &str,
        _code_verifier: &str,
    ) -> Result<OidcTokenFetch, String> {
        self.state()
            .oidc_exchange_responses
            .pop_front()
            .expect("unexpected exchange_oidc_code call")
    }

    fn fetch_oidc_userinfo_email(&self, _access_token: &str) -> Result<Option<String>, String> {
        self.state()
            .userinfo_emails
            .pop_front()
            .expect("unexpected fetch_oidc_userinfo_email call")
    }

    fn redeem_cdk(&self, access_token: &str, code: &str) -> Result<RedeemFetch, String> {
        let mut state = self.state();
        state
            .redeem_calls
            .push((access_token.to_owned(), code.to_owned()));
        state
            .redeem_responses
            .pop_front()
            .expect("unexpected redeem_cdk call")
    }

    fn fetch_desktop_summary(
        &self,
        _email: &str,
        access_token: &str,
    ) -> Result<SummaryFetch, String> {
        let mut state = self.state();
        state.summary_tokens.push(access_token.to_owned());
        state
            .summary_responses
            .pop_front()
            .expect("unexpected fetch_desktop_summary call")
    }

    fn create_desktop_api_key(
        &self,
        access_token: &str,
        label: &str,
    ) -> Result<KeyCreateFetch, String> {
        let mut state = self.state();
        state
            .key_create_calls
            .push((access_token.to_owned(), label.to_owned()));
        state
            .key_create_responses
            .pop_front()
            .expect("unexpected create_desktop_api_key call")
    }
}

fn trial_summary(email: &str, has_key: bool) -> AccountSummary {
    AccountSummary {
        signed_in: true,
        email: Some(email.into()),
        tenant_id: Some("ten_mock_1".into()),
        tenant_name: Some("Mock Workspace".into()),
        tier: Some("trial".into()),
        workspace_mode: "trial".into(),
        call_ready: true,
        has_byok_credential: false,
        has_gateway_api_key: has_key,
        trial_enabled: true,
        trial_provisioned: true,
        trial_total_tokens: 100_000,
        trial_used_tokens: 0,
        trial_remaining_tokens: 100_000,
        trial_expire_at: None,
        trial_exhausted: false,
        requests_30d: 0,
        saved_tokens_30d: 0,
        saved_pct_30d: 0.0,
        ..AccountSummary::signed_out()
    }
}

#[test]
fn sandbox_full_onboarding_register_verify_trial_auto_apply_and_logout_preserves_codex() {
    let mut desktop = Desktop::sandbox().unwrap();
    let account = SandboxAccountService::sandbox();

    let initial = account.summary().unwrap();
    assert!(!initial.signed_in);
    assert_eq!(initial.workspace_mode, "signed_out");

    assert!(account.register("invalid-email", "strongpass123").is_err());
    assert!(account.register("alice@example.com", "short").is_err());

    let registered = account
        .register("  Alice@Example.com ", "strongpass123")
        .unwrap();
    assert_eq!(registered.status, "verify_required");
    assert_eq!(registered.email, "alice@example.com");
    assert_eq!(registered.retry_after_seconds, 60);
    assert!(registered.summary.is_none());

    assert!(account.verify_email("alice@example.com", "12345").is_err());
    assert!(account.verify_email("alice@example.com", "000000").is_err());

    let resent = account.resend_code("alice@example.com").unwrap();
    assert_eq!(resent.email, "alice@example.com");
    assert_eq!(resent.retry_after_seconds, 60);

    let verified = account.verify_email("alice@example.com", "123456").unwrap();
    assert!(verified.signed_in);
    assert_eq!(verified.email.as_deref(), Some("alice@example.com"));
    assert_eq!(verified.workspace_mode, "trial");
    assert!(verified.call_ready);
    assert!(verified.trial_enabled);
    assert!(verified.trial_provisioned);
    assert_eq!(verified.trial_total_tokens, 100_000);
    assert_eq!(verified.trial_remaining_tokens, 100_000);

    let fetched = account.summary().unwrap();
    assert_eq!(fetched, verified);

    let outcome = account.auto_apply(&mut desktop, Some(Client::Codex)).unwrap();
    assert_eq!(outcome.applied.len(), 1);
    assert_eq!(outcome.applied[0].client, Client::Codex);
    assert_eq!(outcome.applied[0].state, "simulated");
    assert!(outcome.summary.signed_in);
    assert!(outcome.summary.has_gateway_api_key);

    let serialized_outcome = serde_json::to_string(&outcome).unwrap();
    assert!(
        !serialized_outcome.contains("kvx_"),
        "AutoApplyOutcome must never expose plaintext key: {serialized_outcome}"
    );

    let codex_before = &desktop.status().clients[0];
    assert!(codex_before.configured);
    assert_eq!(codex_before.model.as_deref(), Some("korvexor/auto"));
    assert!(codex_before.key_mask.is_some());

    let logged_out = account.logout().unwrap();
    assert!(!logged_out.signed_in);
    assert_eq!(logged_out.workspace_mode, "signed_out");
    assert!(!account.summary().unwrap().signed_in);

    let codex_after = &desktop.status().clients[0];
    assert!(codex_after.configured);
    assert_eq!(codex_after.model.as_deref(), Some("korvexor/auto"));
    assert!(codex_after.key_mask.is_some());
    assert!(desktop.download_key(Client::Codex, None).is_ok());
}

#[test]
fn sandbox_one_click_auto_apply_targets_installed_unconfigured_clients_and_login_turnstile() {
    let mut desktop = Desktop::sandbox().unwrap();
    let account = SandboxAccountService::sandbox();

    assert!(account.auto_apply(&mut desktop, None).is_err());

    let turnstile = account.login("bob@example.com", "turnstile").unwrap();
    assert_eq!(turnstile.status, "turnstile_required");
    assert_eq!(turnstile.web_login_url.as_deref(), Some(ACCOUNTS_ROOT));
    assert!(turnstile.summary.is_none());

    assert!(account.login("bob@example.com", "").is_err());
    assert!(account.login("bob@example.com", "1234567").is_err());

    let signed_in = account.login("bob@example.com", "validpass123").unwrap();
    assert_eq!(signed_in.status, "signed_in");
    assert_eq!(signed_in.email, "bob@example.com");
    assert!(signed_in.summary.as_ref().is_some_and(|s| s.signed_in));

    let outcome = account.auto_apply(&mut desktop, None).unwrap();
    assert_eq!(outcome.applied.len(), Client::COUNT);
    assert_eq!(outcome.applied[0].client, Client::Codex);
    assert_eq!(outcome.applied[0].state, "simulated");
    assert_eq!(outcome.applied[1].client, Client::Claude);
    assert_eq!(outcome.applied[1].state, "import");
    assert_eq!(outcome.applied[2].client, Client::ClaudeCode);
    assert_eq!(outcome.applied[2].state, "configured");
    assert_eq!(outcome.applied[3].client, Client::Cursor);
    assert_eq!(outcome.applied[3].state, "cursor_setup");
    assert_eq!(outcome.applied[4].client, Client::OpenCode);
    assert_eq!(outcome.applied[4].state, "configured");

    desktop.confirm_manual_import(Client::Claude).unwrap();
    desktop.confirm_manual_import(Client::Cursor).unwrap();

    let nothing_left = account.auto_apply(&mut desktop, None).unwrap_err();
    assert_eq!(nothing_left, "当前没有需要自动配置的已安装客户端");
}

#[test]
fn summary_and_key_create_refresh_once_on_401_and_persist_rotated_tokens() {
    let mut desktop = Desktop::sandbox().unwrap();
    let backend = MockBackend::default();
    let store = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_1".into(),
        refresh_token: "ref_1".into(),
        email: "alice@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });

    {
        let mut s = backend.state();
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_2".into(),
                refresh_token: "ref_2".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.summary_responses
            .push_back(Ok(SummaryFetch::Ok(trial_summary("alice@example.com", false))));
    }

    let service = AccountService::new(backend.clone(), store.clone());
    let summary = service.summary().unwrap();
    assert!(summary.signed_in);
    assert_eq!(summary.email.as_deref(), Some("alice@example.com"));
    assert_eq!(
        store.read_session().unwrap(),
        Some(AccountSession {
            access_token: "acc_2".into(),
            refresh_token: "ref_2".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        })
    );
    {
        let s = backend.state();
        assert_eq!(s.summary_tokens, vec!["acc_1", "acc_2"]);
        assert_eq!(s.refresh_tokens, vec!["ref_1"]);
    }

    {
        let mut s = backend.state();
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_3".into(),
                refresh_token: "ref_3".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Created("kvx_mock_secret_987654".into())));
        s.summary_responses
            .push_back(Ok(SummaryFetch::Ok(trial_summary("alice@example.com", true))));
    }

    let outcome = service
        .auto_apply(&mut desktop, Some(Client::Codex))
        .unwrap();
    assert_eq!(outcome.applied.len(), 1);
    assert_eq!(outcome.applied[0].client, Client::Codex);
    assert_eq!(outcome.applied[0].state, "simulated");
    assert!(outcome.summary.has_gateway_api_key);
    assert!(!serde_json::to_string(&outcome)
        .unwrap()
        .contains("kvx_mock_secret_987654"));

    assert_eq!(
        store.read_session().unwrap(),
        Some(AccountSession {
            access_token: "acc_3".into(),
            refresh_token: "ref_3".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        })
    );
    {
        let s = backend.state();
        assert_eq!(
            s.key_create_calls,
            vec![
                ("acc_2".to_owned(), "Korvexor Desktop (Codex)".to_owned()),
                ("acc_3".to_owned(), "Korvexor Desktop (Codex)".to_owned()),
            ]
        );
        assert_eq!(s.refresh_tokens, vec!["ref_1", "ref_2"]);
    }

    let codex = &desktop.status().clients[0];
    assert!(codex.configured);
    assert_eq!(codex.model.as_deref(), Some("korvexor/auto"));
    assert_eq!(codex.key_mask.as_deref(), Some("••••7654"));
}

#[test]
fn refresh_unauthorized_clears_account_session_only_and_preserves_client_keys() {
    let mut desktop = Desktop::sandbox().unwrap();
    desktop
        .apply(Client::Codex, "existing-codex-key-1111")
        .unwrap();
    desktop
        .apply(Client::Claude, "existing-claude-key-2222")
        .unwrap();

    let backend = MockBackend::default();
    let store = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_expired".into(),
        refresh_token: "ref_revoked".into(),
        email: "alice@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });
    {
        let mut s = backend.state();
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Unauthorized));
    }

    let service = AccountService::new(backend, store.clone());
    let summary = service.summary().unwrap();
    assert!(!summary.signed_in);
    assert_eq!(summary.workspace_mode, "signed_out");
    assert_eq!(store.read_session().unwrap(), None);

    assert_eq!(
        desktop.download_key(Client::Codex, None).unwrap(),
        "existing-codex-key-1111"
    );
    assert_eq!(
        desktop.download_key(Client::Claude, None).unwrap(),
        "existing-claude-key-2222"
    );
    assert!(desktop.status().clients[0].configured);
}

#[test]
fn refresh_transient_5xx_preserves_account_session() {
    let backend = MockBackend::default();
    let initial_session = AccountSession {
        access_token: "acc_expired".into(),
        refresh_token: "ref_still_valid".into(),
        email: "alice@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    };
    let store = MemorySessionStore::with_session(initial_session.clone());
    {
        let mut s = backend.state();
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
        s.refresh_responses
            .push_back(Err("刷新登录状态失败（HTTP 503）".into()));
    }

    let service = AccountService::new(backend, store.clone());
    let err = service.summary().unwrap_err();
    assert!(err.contains("503"));
    assert_eq!(store.read_session().unwrap(), Some(initial_session));
}

#[test]
fn summary_404_returns_degraded_basic_fallback_without_blocking() {
    let backend = MockBackend::default();
    let store = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_ok".into(),
        refresh_token: "ref_ok".into(),
        email: "basic@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });
    backend.state().summary_responses.push_back(Ok(
        SummaryFetch::NotFoundFallback(AccountSummary::basic_fallback("basic@example.com")),
    ));

    let service = AccountService::new(backend, store);
    let summary = service.summary().unwrap();
    assert!(summary.signed_in);
    assert!(summary.degraded);
    assert_eq!(summary.workspace_mode, "basic");
    assert_eq!(summary.email.as_deref(), Some("basic@example.com"));
}

#[test]
fn relay_download_auto_issues_and_caches_key_when_signed_in_and_local_key_missing() {
    let desktop = Desktop::sandbox().unwrap();
    let backend = MockBackend::default();
    let store = MemorySessionStore::default();
    let service = AccountService::new(backend.clone(), store.clone());

    assert!(service
        .resolve_download_key(&desktop, Client::Codex, None)
        .is_err());

    assert_eq!(
        service
            .resolve_download_key(&desktop, Client::Codex, Some("  supplied-key-0001  "))
            .unwrap(),
        "supplied-key-0001"
    );
    assert!(backend.state().key_create_calls.is_empty());

    store
        .save_session(&AccountSession {
            access_token: "acc_stale".into(),
            refresh_token: "ref_valid".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        })
        .unwrap();
    {
        let mut s = backend.state();
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_fresh".into(),
                refresh_token: "ref_fresh".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Created("kvx_relay_cached_5555".into())));
    }

    let issued = service
        .resolve_download_key(&desktop, Client::Codex, None)
        .unwrap();
    assert_eq!(issued, "kvx_relay_cached_5555");
    assert_eq!(
        desktop.download_key(Client::Codex, None).unwrap(),
        "kvx_relay_cached_5555"
    );
    assert_eq!(backend.state().key_create_calls.len(), 2);

    let reused = service
        .resolve_download_key(&desktop, Client::Codex, None)
        .unwrap();
    assert_eq!(reused, "kvx_relay_cached_5555");
    assert_eq!(backend.state().key_create_calls.len(), 2);
}

#[test]
fn validate_external_url_rejects_evil_and_non_https_urls() {
    assert!(validate_external_url("https://www.korvexor.com/pricing").is_ok());
    assert!(validate_external_url("https://console.korvexor.cn/billing").is_ok());
    assert!(validate_external_url("https://accounts.korvexor.cn/login").is_ok());

    for bad in [
        "",
        "http://www.korvexor.com/",
        "http://console.korvexor.cn/billing",
        "javascript:alert(1)",
        "file:///C:/Windows/System32/calc.exe",
        "https://evil.example.com/phish",
        "https://console.korvexor.cn.evil.com/billing",
        "https://user:pass@console.korvexor.cn/billing",
        "https://console.korvexor.cn:8443/billing",
    ] {
        assert!(
            validate_external_url(bad).is_err(),
            "expected URL to be rejected: {bad}"
        );
    }
}

#[test]
fn auto_apply_none_preserves_partial_success_when_one_client_fails() {
    let mut desktop = Desktop::sandbox().unwrap();
    let backend = MockBackend::default();
    let store = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_ok".into(),
        refresh_token: "ref_ok".into(),
        email: "partial@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });

    {
        let mut s = backend.state();
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Created("kvx_codex_partial_1111".into())));
        s.key_create_responses
            .push_back(Err("Claude 配额暂不可用".into()));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Created("kvx_cc_partial_2222".into())));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Created("kvx_cur_partial_3333".into())));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Created("kvx_oc_partial_4444".into())));
        s.summary_responses.push_back(Ok(SummaryFetch::Ok(
            trial_summary("partial@example.com", true),
        )));
    }

    let service = AccountService::new(backend.clone(), store);
    let outcome = service.auto_apply(&mut desktop, None).unwrap();
    assert_eq!(outcome.applied.len(), Client::COUNT);
    assert_eq!(outcome.applied[0].client, Client::Codex);
    assert_eq!(outcome.applied[0].state, "simulated");
    assert_eq!(outcome.applied[1].client, Client::Claude);
    assert_eq!(outcome.applied[1].state, "error");
    assert_eq!(outcome.applied[1].message, "Claude 配额暂不可用");
    assert!(outcome.applied[1].profile_path.is_none());
    assert!(outcome.summary.signed_in);
    assert!(outcome.summary.has_gateway_api_key);
    assert_eq!(outcome.message, "部分客户端已自动配置，另有 1 个客户端未完成");

    let status = desktop.status();
    assert!(status.clients[0].configured);
    assert!(!status.clients[1].configured);
    assert!(status.clients[Client::ClaudeCode.index()].configured);
    assert!(status.clients[Client::OpenCode.index()].configured);

    backend
        .state()
        .key_create_responses
        .push_back(Err("单目标签发失败".into()));
    let single_err = service
        .auto_apply(&mut desktop, Some(Client::Claude))
        .unwrap_err();
    assert_eq!(single_err, "单目标签发失败");

    let mut fresh_desktop = Desktop::sandbox().unwrap();
    {
        let mut s = backend.state();
        s.key_create_responses
            .push_back(Err("Codex 签发失败".into()));
        s.key_create_responses
            .push_back(Err("Claude 签发失败".into()));
        s.key_create_responses
            .push_back(Err("ClaudeCode 签发失败".into()));
        s.key_create_responses
            .push_back(Err("Cursor 签发失败".into()));
        s.key_create_responses
            .push_back(Err("OpenCode 签发失败".into()));
    }
    let all_failed = service.auto_apply(&mut fresh_desktop, None).unwrap_err();
    assert!(all_failed.contains("Codex 签发失败"));
    assert!(all_failed.contains("Claude 签发失败"));
}

#[test]
fn cache_key_if_absent_preserves_existing_key_and_rejects_non_idle_transaction() {
    let mut desktop = Desktop::sandbox().unwrap();

    desktop
        .cache_key_if_absent(Client::Codex, "first-cached-key")
        .unwrap();
    assert_eq!(
        desktop.download_key(Client::Codex, None).unwrap(),
        "first-cached-key"
    );

    desktop
        .cache_key_if_absent(Client::Codex, "second-overwrite-key")
        .unwrap();
    assert_eq!(
        desktop.download_key(Client::Codex, None).unwrap(),
        "first-cached-key"
    );

    desktop
        .apply(Client::Claude, "claude-active-key")
        .unwrap();
    let restore = desktop.restore(Client::Claude).unwrap();
    assert_eq!(restore.state, "restore_confirmation");
    assert!(desktop
        .cache_key_if_absent(Client::Claude, "new-claude-key")
        .is_err());
    assert_eq!(
        desktop.download_key(Client::Claude, None).unwrap(),
        "claude-active-key"
    );
}

#[test]
fn double_401_stops_after_single_refresh_retry_without_looping() {
    let backend = MockBackend::default();
    let store = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_1".into(),
        refresh_token: "ref_1".into(),
        email: "loop@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });
    {
        let mut s = backend.state();
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_2".into(),
                refresh_token: "ref_2".into(),
                email: "loop@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
    }

    let service = AccountService::new(backend.clone(), store.clone());
    let summary = service.summary().expect("double 401 should transition to signed_out");
    assert!(!summary.signed_in);
    assert_eq!(summary.workspace_mode, "signed_out");
    assert_eq!(store.read_session().unwrap(), None);
    {
        let s = backend.state();
        assert_eq!(s.summary_tokens, vec!["acc_1", "acc_2"]);
        assert_eq!(s.refresh_tokens, vec!["ref_1"]);
    }

    store
        .save_session(&AccountSession {
            access_token: "acc_2".into(),
            refresh_token: "ref_2".into(),
            email: "loop@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        })
        .unwrap();

    {
        let mut s = backend.state();
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_3".into(),
                refresh_token: "ref_3".into(),
                email: "loop@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Unauthorized));
    }

    let key_err = service
        .issue_gateway_api_key("Korvexor Desktop (Codex)")
        .unwrap_err();
    assert_eq!(key_err, "登录状态已过期，请重新登录");
    {
        let s = backend.state();
        assert_eq!(
            s.key_create_calls,
            vec![
                ("acc_2".to_owned(), "Korvexor Desktop (Codex)".to_owned()),
                ("acc_3".to_owned(), "Korvexor Desktop (Codex)".to_owned()),
            ]
        );
        assert_eq!(s.refresh_tokens, vec!["ref_1", "ref_2"]);
    }
    assert_eq!(store.read_session().unwrap(), None);
}

#[test]
fn refresh_once_after_logout_does_not_call_refresh_or_resurrect_session() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct ClearBeforeRefreshBackend {
        store: MemorySessionStore,
        refresh_calls: Arc<AtomicUsize>,
    }

    impl AccountBackend for ClearBeforeRefreshBackend {
        fn register_personal(&self, _: &str, _: &str) -> Result<ParsedRegister, String> {
            unreachable!()
        }
        fn verify_email(&self, _: &str, _: &str) -> Result<AccountSession, String> {
            unreachable!()
        }
        fn resend_code(&self, _: &str) -> Result<ResendResponse, String> {
            unreachable!()
        }
        fn login(&self, _: &str, _: &str) -> Result<ParsedLogin, String> {
            unreachable!()
        }
        fn refresh(&self, _: &str, _: &str) -> Result<RefreshFetch, String> {
            self.refresh_calls.fetch_add(1, Ordering::SeqCst);
            Ok(RefreshFetch::Refreshed(AccountSession {
                access_token: "acc_resurrected".into(),
                refresh_token: "ref_resurrected".into(),
                email: "ghost@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            }))
        }
        fn fetch_desktop_summary(&self, _: &str, _: &str) -> Result<SummaryFetch, String> {
            self.store.clear_session()?;
            Ok(SummaryFetch::Unauthorized)
        }
        fn create_desktop_api_key(&self, _: &str, _: &str) -> Result<KeyCreateFetch, String> {
            unreachable!()
        }
    }

    let store_a = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_old".into(),
        refresh_token: "ref_old".into(),
        email: "ghost@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });
    let refresh_calls = Arc::new(AtomicUsize::new(0));
    let service_a = AccountService::new(
        ClearBeforeRefreshBackend {
            store: store_a.clone(),
            refresh_calls: Arc::clone(&refresh_calls),
        },
        store_a.clone(),
    );

    let summary_a = service_a.summary().unwrap();
    assert!(!summary_a.signed_in);
    assert_eq!(summary_a.workspace_mode, "signed_out");
    assert_eq!(refresh_calls.load(Ordering::SeqCst), 0);
    assert_eq!(store_a.read_session().unwrap(), None);

    struct BarrierRefreshBackend {
        entered_refresh: Arc<Barrier>,
        allow_refresh_return: Arc<Barrier>,
    }

    impl AccountBackend for BarrierRefreshBackend {
        fn register_personal(&self, _: &str, _: &str) -> Result<ParsedRegister, String> {
            unreachable!()
        }
        fn verify_email(&self, _: &str, _: &str) -> Result<AccountSession, String> {
            unreachable!()
        }
        fn resend_code(&self, _: &str) -> Result<ResendResponse, String> {
            unreachable!()
        }
        fn login(&self, _: &str, _: &str) -> Result<ParsedLogin, String> {
            unreachable!()
        }
        fn refresh(&self, _: &str, _: &str) -> Result<RefreshFetch, String> {
            self.entered_refresh.wait();
            self.allow_refresh_return.wait();
            Ok(RefreshFetch::Refreshed(AccountSession {
                access_token: "acc_resurrected".into(),
                refresh_token: "ref_resurrected".into(),
                email: "ghost@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            }))
        }
        fn fetch_desktop_summary(&self, _: &str, _: &str) -> Result<SummaryFetch, String> {
            Ok(SummaryFetch::Unauthorized)
        }
        fn create_desktop_api_key(&self, _: &str, _: &str) -> Result<KeyCreateFetch, String> {
            unreachable!()
        }
    }

    let entered_refresh = Arc::new(Barrier::new(2));
    let allow_refresh_return = Arc::new(Barrier::new(2));
    let store_b = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_inflight".into(),
        refresh_token: "ref_inflight".into(),
        email: "ghost@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });
    let service_b = Arc::new(AccountService::new(
        BarrierRefreshBackend {
            entered_refresh: Arc::clone(&entered_refresh),
            allow_refresh_return: Arc::clone(&allow_refresh_return),
        },
        store_b.clone(),
    ));

    let bg_service = Arc::clone(&service_b);
    let handle = std::thread::spawn(move || bg_service.summary());

    entered_refresh.wait();
    let logged_out = service_b.logout().unwrap();
    assert!(!logged_out.signed_in);
    allow_refresh_return.wait();

    let summary_b = handle.join().unwrap().unwrap();
    assert!(!summary_b.signed_in);
    assert_eq!(summary_b.workspace_mode, "signed_out");
    assert_eq!(store_b.read_session().unwrap(), None);
}

#[test]
fn oidc_session_resolves_email_via_userinfo_and_refreshes_via_oauth_token_not_v1_auth() {
    let backend = MockBackend::default();
    let store = MemorySessionStore::default();
    {
        let mut s = backend.state();
        s.oidc_exchange_responses.push_back(Ok(OidcTokenFetch::Tokens {
            access_token: "oidc_acc_1".into(),
            refresh_token: "oidc_ref_1".into(),
        }));
        s.userinfo_emails
            .push_back(Ok(Some("oidc-user@korvexor.cn".into())));
        s.summary_responses.push_back(Ok(SummaryFetch::Ok(
            trial_summary("oidc-user@korvexor.cn", false),
        )));
    }

    let service = AccountService::new(backend.clone(), store.clone());
    let summary = service
        .complete_oidc_exchange("code_1", "http://127.0.0.1:4321/callback", "verifier_1")
        .unwrap();
    assert!(summary.signed_in);
    assert_eq!(summary.email.as_deref(), Some("oidc-user@korvexor.cn"));

    let saved = store.read_session().unwrap().unwrap();
    assert_eq!(saved.auth_origin, AuthOrigin::Oidc);
    assert_eq!(saved.email, "oidc-user@korvexor.cn");

    // On 401 during CDK redeem, OIDC session MUST refresh via `refresh_oidc`, never `refresh`.
    {
        let mut s = backend.state();
        s.redeem_responses.push_back(Ok(RedeemFetch::Unauthorized));
        s.oidc_refresh_responses
            .push_back(Ok(OidcTokenFetch::Tokens {
                access_token: "oidc_acc_2".into(),
                refresh_token: "oidc_ref_2".into(),
            }));
        s.redeem_responses
            .push_back(Ok(RedeemFetch::Redeemed(ParsedRedeem {
                effect: "ACTIVATED".into(),
                duration_days: 30,
                current_period_end: Some("2027-02-01T00:00:00Z".into()),
                plan_display_name: Some("Pro 专业版".into()),
                code_prefix: Some("KVX-TEST".into()),
                target_tier: Some("pro".into()),
                trial_tokens_granted: None,
                trial_grant_skipped_reason: None,
            })));
        s.summary_responses.push_back(Ok(SummaryFetch::Ok(
            trial_summary("oidc-user@korvexor.cn", false),
        )));
    }

    let redeemed = service.redeem_cdk(" ｋｖｘ－ｔｅｓｔ－０００１ ").unwrap();
    assert_eq!(redeemed.effect, "ACTIVATED");
    assert_eq!(redeemed.duration_days, 30);
    assert_eq!(redeemed.summary.tier.as_deref(), Some("pro"));
    assert_eq!(
        store.read_session().unwrap().unwrap().auth_origin,
        AuthOrigin::Oidc
    );
    let s = backend.state();
    assert!(s.refresh_tokens.is_empty(), "OIDC must not call /v1/auth/refresh");
    assert_eq!(s.oidc_refresh_tokens, vec!["oidc_ref_1"]);
    assert_eq!(
        s.redeem_calls,
        vec![
            ("oidc_acc_1".to_owned(), "KVX-TEST-0001".to_owned()),
            ("oidc_acc_2".to_owned(), "KVX-TEST-0001".to_owned()),
        ]
    );
}

#[test]
fn post_refresh_unauthorized_clears_broken_session_across_summary_redeem_and_key_issue() {
    // 1. summary_for_session: 401 -> refreshed -> still 401 => clears store & returns signed_out()
    let backend = MockBackend::default();
    let store = MemorySessionStore::with_session(AccountSession {
        access_token: "acc_stale".into(),
        refresh_token: "ref_1".into(),
        email: "broken@example.com".into(),
        auth_origin: AuthOrigin::Direct,
    });
    {
        let mut s = backend.state();
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_still_bad".into(),
                refresh_token: "ref_2".into(),
                email: "broken@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
    }
    let service = AccountService::new(backend.clone(), store.clone());
    let summary = service.summary().expect("summary should transition cleanly to signed_out");
    assert!(!summary.signed_in);
    assert_eq!(summary.workspace_mode, "signed_out");
    assert_eq!(store.read_session().unwrap(), None);

    // 2. redeem_cdk: 401 -> refreshed -> still 401 => clears store & returns expired error
    store
        .save_session(&AccountSession {
            access_token: "acc_stale".into(),
            refresh_token: "ref_1".into(),
            email: "broken@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        })
        .unwrap();
    {
        let mut s = backend.state();
        s.redeem_responses.push_back(Ok(RedeemFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_still_bad".into(),
                refresh_token: "ref_2".into(),
                email: "broken@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.redeem_responses.push_back(Ok(RedeemFetch::Unauthorized));
    }
    let err = service
        .redeem_cdk("KVX-TEST-0001")
        .expect_err("post-refresh 401 must fail redeem_cdk");
    assert!(err.contains("已过期"));
    assert_eq!(store.read_session().unwrap(), None);

    // 3. issue_gateway_api_key: 401 -> refreshed -> still 401 => clears store & returns expired error
    store
        .save_session(&AccountSession {
            access_token: "acc_stale".into(),
            refresh_token: "ref_1".into(),
            email: "broken@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        })
        .unwrap();
    {
        let mut s = backend.state();
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_still_bad".into(),
                refresh_token: "ref_2".into(),
                email: "broken@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Unauthorized));
    }
    let err = service
        .issue_gateway_api_key("Korvexor Desktop (Codex)")
        .expect_err("post-refresh 401 must fail issue_gateway_api_key");
    assert!(err.contains("已过期"));
    assert_eq!(store.read_session().unwrap(), None);
}

#[test]
fn login_rejects_when_newly_issued_session_fails_summary_auth_check() {
    let backend = MockBackend::default();
    let store = MemorySessionStore::default();
    {
        let mut s = backend.state();
        s.login_responses
            .push_back(Ok(ParsedLogin::Authenticated(AccountSession {
                access_token: "bad_acc".into(),
                refresh_token: "bad_ref".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            })));
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Unauthorized));
    }
    let service = AccountService::new(backend, store.clone());
    let err = service
        .login("alice@example.com", "strongpass123")
        .expect_err("login must not report signed_in when summary auth fails");
    assert_eq!(err, "登录凭据校验失败，请重试");
    assert_eq!(store.read_session().unwrap(), None);
}

#[test]
fn refresh_download_key_mints_fresh_key_with_jwt_refresh_when_signed_in() {
    let backend = MockBackend::default();
    let store = MemorySessionStore::default();
    let service = AccountService::new(backend.clone(), store.clone());

    assert_eq!(service.refresh_download_key(Client::Codex).unwrap(), None);

    store
        .save_session(&AccountSession {
            access_token: "acc_old".into(),
            refresh_token: "ref_old".into(),
            email: "alice@example.com".into(),
            auth_origin: AuthOrigin::Direct,
        })
        .unwrap();
    {
        let mut s = backend.state();
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_fresh".into(),
                refresh_token: "ref_fresh".into(),
                email: "alice@example.com".into(),
                auth_origin: AuthOrigin::Direct,
            },
        )));
        s.key_create_responses
            .push_back(Ok(KeyCreateFetch::Created("kvx_live_fresh_download_key".into())));
    }

    let fresh = service
        .refresh_download_key(Client::Codex)
        .expect("refresh_download_key should succeed")
        .expect("signed in user should get fresh key");
    assert_eq!(fresh, "kvx_live_fresh_download_key");
}
