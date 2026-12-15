use gateway_desktop::account::{
    ACCOUNTS_ROOT, AccountBackend, AccountService, AccountSession, AccountSummary,
    KeyCreateFetch, MemorySessionStore, ParsedLogin, ParsedRegister, RefreshFetch, ResendResponse,
    SandboxAccountService, SessionStore, SummaryFetch, validate_external_url,
};
use gateway_desktop::desktop::{Client, Desktop};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct MockState {
    summary_responses: VecDeque<Result<SummaryFetch, String>>,
    refresh_responses: VecDeque<Result<RefreshFetch, String>>,
    key_create_responses: VecDeque<Result<KeyCreateFetch, String>>,
    register_responses: VecDeque<Result<ParsedRegister, String>>,
    login_responses: VecDeque<Result<ParsedLogin, String>>,
    verify_responses: VecDeque<Result<AccountSession, String>>,
    resend_responses: VecDeque<Result<ResendResponse, String>>,
    summary_tokens: Vec<String>,
    refresh_tokens: Vec<String>,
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
    assert_eq!(outcome.applied.len(), 2);
    assert_eq!(outcome.applied[0].client, Client::Codex);
    assert_eq!(outcome.applied[0].state, "simulated");
    assert_eq!(outcome.applied[1].client, Client::Claude);
    assert_eq!(outcome.applied[1].state, "import");

    desktop.confirm_manual_import(Client::Claude).unwrap();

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
    });

    {
        let mut s = backend.state();
        s.summary_responses.push_back(Ok(SummaryFetch::Unauthorized));
        s.refresh_responses.push_back(Ok(RefreshFetch::Refreshed(
            AccountSession {
                access_token: "acc_2".into(),
                refresh_token: "ref_2".into(),
                email: "alice@example.com".into(),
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
