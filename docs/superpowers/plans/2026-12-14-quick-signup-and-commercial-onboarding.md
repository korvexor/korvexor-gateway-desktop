# Gateway 桌面工具快捷邮箱注册、商业化快速上手与官网品牌视觉统一实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 为 `korvexor-gateway-desktop` 增加内置快捷邮箱注册（邮箱 + 密码 + 6 位验证码）与登录、自动签发 Gateway API Key 并一键配置 Codex/Claude、5 态紧凑商业化上手引导条（展示 10 万免费体验包余量与 30 天 AST 省钱数据、控制台/升级入口），并将全界面视觉配色与 Korvexor 官网（Light Slate + Cyan `#0e7490`）保持完全一致。

**Architecture:**
- 新增纯 Rust 核心模块 `src/account.rs`（DTO、校验、Accounts/Gateway JSON 解析、Turnstile 降级识别、外链主机白名单、全套单元测试）及仅生产构建编译的 `src/account/live.rs`（复用 `reqwest::blocking::Client`，`https_only(true)` + `no_proxy()` + `redirect(none)` + 15s 超时 + 64 KiB 响应上限，零新增 Cargo 依赖）。
- 扩展 `src/desktop/credentials.rs` 与 `packaging/windows/gateway-data-actions.cs` 增加 `account-access`、`account-refresh`、`account-email` 凭据槽位与卸载清理（退出账号绝不清理 Codex/Claude Key）。
- 新增 `src/desktop/account_commands.rs` 提供 8 个 Tauri IPC 命令（受 `AppActivity` 互斥保护、含 401 自动 refresh 一次、老 Gateway `/v1/desktop/summary` 404 优雅降级、Sandbox 内存模拟）。
- 调整 `tauri.conf.json` 窗口高度至 `760×560`，在 `ui/styles.css` 完整迁移至官网 Light Slate + Cyan `#0e7490` 品牌主题，并在 `ui/index.html` + `ui/app.js` 实现顶栏账号/控制台按钮、52px 5 态上手引导条、`<dialog id="account-dialog">` 及 `#key-editor` 联动。

**Tech Stack:** Rust 2024, Tauri 2, `reqwest` 0.12 (`blocking`, `rustls-tls`), `keyring` 3.6, Vanilla HTML/CSS/JS（零外部字体/脚本依赖，遵守既有 CSP）, Node `node:test`。

**Repo:** `d:\work\ai\korvexor\korvexor-gateway-desktop`（当前分支 `main`，注意绝不暂存/提交本地未跟踪的 `findings.md` / `progress.md` / `task_plan.md`）

---

### Task 1: 纯 Rust 账号核心模块 `src/account.rs`（校验、解析、外链白名单与单测）

**Files:**
- Create: `src/account.rs`
- Modify: `src/lib.rs`

- [ ] **Step 1: 在 `src/lib.rs` 导出 `pub mod account;` 并创建 `src/account.rs` 骨架与单元测试**

单元测试覆盖：
1. `validates_email_password_and_six_digit_code`：非法邮箱、少于 8 位密码、非 6 位数字验证码返回清晰中文错误；合法输入规范化为 trimmed lowercase email。
2. `parses_accounts_register_verification_required_and_existing_email_conflict`：解析 `POST /v1/auth/register/personal` 的 `emailVerificationRequired: true` 成功态、`409` / `AUTH_CONFLICT` 已注册态（标记 `email_exists = true`）、`429` 频控态。
3. `parses_accounts_login_success_and_turnstile_challenge`：解析登录成功返回的 `accessToken`, `refreshToken`, `user.email`；解析 Turnstile 触发错误（如 `turnstile` / `CAPTCHA` / `HUMAN_VERIFICATION`）为 `LoginOutcome::TurnstileRequired`。
4. `parses_accounts_resend_retry_after_and_refresh_tokens`：解析重发冷却秒数与 refresh 新令牌对。
5. `parses_gateway_desktop_summary_all_modes_and_404_fallback`：解析 `GET /v1/desktop/summary` 标准信封（`trial` 活跃、`trial` 耗尽、`byok`、`setup_required`）以及 `404` 降级基础摘要。
6. `parses_gateway_key_actions_create_secret`：解析 `POST /v1/key-actions` 响应中的明文 `secret`（兼容 `data.secret` / `data.apiKey` / `data.key`）。
7. `external_url_whitelist_allows_only_korvexor_https_hosts`：仅允许 `https://www.korvexor.com`、`https://console.korvexor.cn`、`https://accounts.korvexor.cn`；拒绝 `http://`、userinfo、未知域名与子域名伪造（如 `console.korvexor.cn.evil.com`）。

- [ ] **Step 2: 运行测试确认失败**

Run: `cargo test --locked --offline --lib account`

- [ ] **Step 3: 完整实现 `src/account.rs`**

核心数据结构与函数：
- 常量：
  - `pub const ACCOUNTS_ROOT: &str = "https://accounts.korvexor.cn";`
  - `pub const CONSOLE_ROOT: &str = "https://console.korvexor.cn";`
  - `pub const WEBSITE_ROOT: &str = "https://www.korvexor.com";`
- DTO：
  - `AccountSession { access_token, refresh_token, email }`（仅 Rust 内部流转，不实现向前端返回的 `Serialize`）
  - `AccountSummary`（`Serialize`, `Clone`）：
    - `signed_in: bool`
    - `email: Option<String>`
    - `tenant_name: Option<String>`
    - `tier: Option<String>`
    - `workspace_mode: String`（`"signed_out" | "trial" | "byok" | "setup_required" | "basic"`）
    - `call_ready: bool`
    - `has_byok_credential: bool`
    - `has_gateway_api_key: bool`
    - `trial_enabled: bool`
    - `trial_provisioned: bool`
    - `trial_total_tokens: u64`
    - `trial_used_tokens: u64`
    - `trial_remaining_tokens: u64`
    - `trial_expire_at: Option<String>`
    - `trial_exhausted: bool`
    - `requests_30d: u64`
    - `saved_tokens_30d: u64`
    - `saved_pct_30d: f64`
    - `console_url: String`
    - `upgrade_url: String`
    - `bind_provider_url: String`
    - `degraded: bool`（老 Gateway 404 时为 `true`）
  - `RegisterResponse`（`Serialize`）：`status: "verify_required" | "signed_in" | "email_exists"`, `email: String`, `retry_after_seconds: u64`, `message: String`, `summary: Option<AccountSummary>`
  - `LoginResponse`（`Serialize`）：`status: "signed_in" | "turnstile_required" | "verify_required"`, `message: String`, `web_login_url: Option<String>`, `summary: Option<AccountSummary>`
  - `ResendResponse`（`Serialize`）：`retry_after_seconds: u64`, `message: String`
- 纯函数：
  - `validate_email(raw: &str) -> Result<String, String>`
  - `validate_password(raw: &str) -> Result<&str, String>`（要求非空且 `chars().count() >= 8`）
  - `validate_verify_code(raw: &str) -> Result<String, String>`（严格 6 位 ASCII 数字）
  - `validate_external_url(raw: &str) -> Result<String, String>`（使用 `url::Url::parse`，校验 `scheme == "https"`, `username().is_empty()`, `password().is_none()`, `port().is_none()`, `host_str()` 属于 `["www.korvexor.com", "console.korvexor.cn", "accounts.korvexor.cn"]`）
  - `parse_register_response(status: u16, body: &[u8], fallback_email: &str) -> Result<ParsedRegister, String>`
  - `parse_login_response(status: u16, body: &[u8], fallback_email: &str) -> Result<ParsedLogin, String>`
  - `parse_verify_response(status: u16, body: &[u8], fallback_email: &str) -> Result<AccountSession, String>`
  - `parse_resend_response(status: u16, body: &[u8]) -> Result<ResendResponse, String>`
  - `parse_refresh_response(status: u16, body: &[u8], fallback_email: &str) -> Result<AccountSession, String>`
  - `parse_desktop_summary(status: u16, body: &[u8], email: &str) -> Result<SummaryFetch, String>`（区分 `Ok(AccountSummary)`, `Unauthorized`, `NotFoundFallback(AccountSummary)`）
  - `parse_created_api_key(status: u16, body: &[u8]) -> Result<KeyCreateFetch, String>`（区分 `Created(String)`, `Unauthorized`）

- [ ] **Step 4: 运行测试并提交**

Run: `cargo test --locked --offline --lib account`
Expected: 全部测试 PASS。

```bash
git add src/account.rs src/lib.rs
git commit -m "feat(account): add pure account validation, API parsers, and URL whitelist"
```

---

### Task 2: 生产 HTTP 客户端 `src/account/live.rs`、账号凭据槽位与卸载清理同步

**Files:**
- Create: `src/account/live.rs`
- Modify: `src/account.rs`（条件挂载 `#[cfg(all(feature = "live", any(windows, target_os = "macos"), not(debug_assertions)))] pub mod live;`）
- Modify: `src/desktop/credentials.rs`
- Modify: `src/desktop.rs`（暴露账号令牌读写/清理内部方法，与 `Client` Key 槽位完全隔离）
- Modify: `packaging/windows/gateway-data-actions.cs`
- Modify: `tests/windows-package.mjs`

- [ ] **Step 1: 在 `tests/windows-package.mjs` 增加卸载凭据清理断言**

断言 `packaging/windows/gateway-data-actions.cs` 在 `RemoveGatewayCredentials` 中清理 `account-access`, `account-refresh`, `account-email` 三个凭据目标。

- [ ] **Step 2: 运行 `node --test tests/windows-package.mjs` 确认新断言失败**

Run: `node --test tests/windows-package.mjs`

- [ ] **Step 3: 实现 `src/account/live.rs`、`credentials.rs` 扩展与 `gateway-data-actions.cs` 清理**

1. `src/account/live.rs`：
   - 统一 `account_http()`：`reqwest::blocking::Client::builder().https_only(true).no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(15)).build()`。
   - 统一 `read_bounded(response, 65_536)` 限制响应体最大 64 KiB。
   - 提供 `register_personal`, `verify_email`, `resend_code`, `login`, `refresh`, `fetch_desktop_summary`, `create_desktop_api_key`。
   - 绝不在错误信息或日志中包含密码、Token、API Key。
2. `src/desktop/credentials.rs` 新增：
```rust
#[derive(Clone, Copy)]
pub(crate) enum AccountSlot {
    Access,
    Refresh,
    Email,
}

impl AccountSlot {
    fn account_name(self) -> &'static str {
        match self {
            Self::Access => "account-access",
            Self::Refresh => "account-refresh",
            Self::Email => "account-email",
        }
    }
}
```
   提供 `pub(crate) fn read_account_slot(slot: AccountSlot) -> Result<Option<String>, String>` 与 `pub(crate) fn set_account_slot(slot: AccountSlot, value: Option<&str>) -> Result<(), String>`。
3. `packaging/windows/gateway-data-actions.cs` 在 `RemoveGatewayCredentials` 增加：
```csharp
        foreach (string slot in new[] { "account-access", "account-refresh", "account-email" })
        {
            delete(slot + "." + AppId);
        }
```

- [ ] **Step 4: 运行 Rust 与 Windows 打包测试并提交**

Run: `cargo test --locked --offline --features live --all-targets` 与 `node --test tests/windows-package.mjs`
Expected: 全部 PASS。

```bash
git add src/account.rs src/account/live.rs src/desktop/credentials.rs src/desktop.rs packaging/windows/gateway-data-actions.cs tests/windows-package.mjs
git commit -m "feat(account): add live HTTPS client, keyring token slots, and uninstall cleanup"
```

---

### Task 3: Tauri 账号 IPC 命令、自动签发 Key 联动与集成测试

**Files:**
- Create: `src/desktop/account_commands.rs`
- Modify: `src/desktop/install_commands.rs`（当用户已登录但尚无本地 Key 时，允许自动签发桌面 Key 供中继下载鉴权）
- Modify: `src/bin/korvexor-gateway-desktop.rs`
- Create: `tests/account.rs`

- [ ] **Step 1: 编写 `tests/account.rs` 沙箱与核心流转测试**

验证：
1. 注册 → 6 位验证码确认 → 获取试用摘要（100,000 Token）→ 自动生成 Key 并一键配置 Codex（`korvexor/auto`）→ 退出账号后 Codex 配置与已保存 Key 仍完好。
2. 401 时尝试刷新一次令牌并重试摘要/建 Key；刷新失败时清除失效账号令牌但保留 Codex/Claude Key。
3. 外链打开命令拒绝非 Korvexor 域名。

- [ ] **Step 2: 运行 `cargo test --locked --offline --test account` 确认失败**

- [ ] **Step 3: 实现 `src/desktop/account_commands.rs` 并接入 `korvexor-gateway-desktop.rs` 与 `install_commands.rs`**

1. Tauri 命令清单（同时注册到 Live 与 Sandbox 两个 `invoke_handler!` 分支）：
   - `account_summary`：检查本地是否已登录，已登录时拉取 `/v1/desktop/summary`（401 自动 refresh 重试一次；404 优雅降级为 `workspace_mode = "basic", degraded = true`）；未登录返回 `AccountSummary::signed_out()`。
   - `account_register(email, password)`：校验后调用 Accounts 注册；若直接返回会话则写入凭据并拉取摘要，否则返回 `verify_required`。
   - `account_verify_email(email, code)`：校验 6 位码后调用 Accounts 确认，保存会话并返回最新 `AccountSummary`。
   - `account_resend_code(email)`：调用重发接口返回冷却秒数。
   - `account_login(email, password)`：调用登录接口；Turnstile 时返回 `status = "turnstile_required"` + `web_login_url = "https://accounts.korvexor.cn"`；成功时保存会话并拉取摘要。
   - `account_logout()`：仅删除 `account-access`、`account-refresh`、`account-email`，**绝不触碰** Codex / Claude Key，返回 `AccountSummary::signed_out()`。
   - `account_auto_apply(client: Option<Client>)`（受 `AppActivity` 互斥保护）：
     - 若传入单个 `client`，为该客户端签发 `"Korvexor Desktop (Codex|Claude)"` Key 并调用 `desktop.apply(client, &secret)`；
     - 若 `client` 为 `None`（一键配置），遍历所有 `installed && !configured` 客户端依次签发并应用；若已全部配置则返回提示。
     - 明文 Key 仅在 Rust 局部作用域存活，绝不返回给前端。
   - `open_account_link(url: String)`：先经 `validate_external_url(&url)` 白名单校验，再 `open::that(valid)`。
2. Sandbox 模式下在 `AccountState` 中使用内存模拟状态（支持注册 → 默认验证码 `123456` → 登录 → 试用体验包 100,000 Token → 自动生成模拟 Key → 退出），方便本地 `cargo run` 联调与回归测试。
3. `install_commands.rs` 的 `prepare_installer`：若未传 `key` 且本地无已保存 Key、但账号已登录，自动调用 `account_commands::create_key_for_client(client)` 签发 Key 供中继下载使用。

- [ ] **Step 4: 运行 Rust 全部测试（含 release 编译检查）并提交**

Run: `cargo test --locked --offline --features live --all-targets`
Expected: 全部测试 PASS。

```bash
git add src/desktop/account_commands.rs src/desktop/install_commands.rs src/bin/korvexor-gateway-desktop.rs tests/account.rs
git commit -m "feat(desktop): add Tauri account IPC commands and zero-copy auto-apply flow"
```

---

### Task 4: 官网统一品牌视觉主题（Light Slate + Cyan `#0e7490`）与窗口尺寸调整

**Files:**
- Modify: `tauri.conf.json`
- Modify: `ui/styles.css`
- Modify: `tests/ui.mjs`

- [ ] **Step 1: 更新 `tauri.conf.json` 窗口尺寸为 `760×560`（`minHeight: 560`）**

- [ ] **Step 2: 完整迁移 `ui/styles.css` 至 Korvexor 官网品牌色系**

精确令牌：
```css
:root {
  --surface: #f8fafc;
  --surface-card: #ffffff;
  --surface-2: #f1f5f9;
  --ink: #0f172a;
  --muted: #64748b;
  --accent: #0e7490;
  --accent-hover: #155e75;
  --accent-soft: #ecfeff;
  --accent-soft-border: #a5f3fc;
  --border: #e2e8f0;
  --shadow-card: 0 1px 2px rgb(15 23 42 / 0.05);
  --ok-bg: #ecfdf5;
  --ok-ink: #047857;
  --ok-border: #a7f3d0;
  --warn-bg: #fffbeb;
  --warn-ink: #b45309;
  --warn-border: #fde68a;
  --error-bg: #fef2f2;
  --error-ink: #b91c1c;
  --error-border: #fecaca;
}
```
样式包含：
- 纯系统字体栈，零外链；
- 顶部栏（`60px`，白色微边底 `#ffffff` + `1px solid #e2e8f0`）及新增的账号胶囊按钮与控制台快捷按钮；
- 52px 紧凑商业化账号引导条（`.onboarding-bar`：默认浅青 `data-tone="promo"` `#ecfeff` / `#a5f3fc` / `#155e75`；琥珀 `data-tone="warn"` `#fffbeb` / `#fde68a` / `#b45309`；正常白卡 `data-tone="active"` `#ffffff` / `#e2e8f0`；存量灰条 `data-tone="muted"` `#f1f5f9` / `#e2e8f0`）；
- 两张白底客户端卡片（`#ffffff` + `#e2e8f0` 边框 + 轻阴影），主按钮 `#0e7490`（hover `#155e75`，白字），次按钮 `#f1f5f9`（hover `#e2e8f0`，`#0f172a` 字），`Auto` 徽标 `#ecfeff` / `#155e75`；
- `<dialog id="account-dialog">`（标签页切换、表单输入聚焦 `#0e7490`、6 位验证码输入、倒计时重发按钮、Turnstile 提示卡、已登录账号概览）；
- `#key-editor` 底部快捷注册 / 自动生成 Key 引导条（`.editor-account-bar`）。

- [ ] **Step 3: 运行现有 UI 测试并提交**

Run: `node --test tests/ui.mjs tests/key-state-ui.mjs`
Expected: 先确认现有断言兼容新主题与布局（如有颜色/结构断言同步更新）。

```bash
git add tauri.conf.json ui/styles.css
git commit -m "style(ui): align desktop theme with official Korvexor Portal light slate and cyan palette"
```

---

### Task 5: 桌面端 HTML 结构与前端交互逻辑（`ui/index.html` + `ui/app.js`）及完整 UI 回归测试

**Files:**
- Modify: `ui/index.html`
- Modify: `ui/app.js`
- Modify: `tests/ui.mjs`
- Modify: `tests/key-state-ui.mjs`

- [ ] **Step 1: 在 `tests/key-state-ui.mjs` 与 `tests/ui.mjs` 新增前端交互与结构回归测试**

新增测试用例：
1. `renders five onboarding bar states based on account summary and client status`：
   - 未登录 & 均未配置 → `promo` 浅青条，含「免费邮箱注册」「登录」；
   - 已登录 & `trial` 活跃 → 显示剩余 Token（`95,800 / 100,000`）与 AST 省钱率，含「一键配置」「控制台 ↗」「升级」；
   - 已登录 & `trial` 耗尽 / `setup_required` → `warn` 琥珀条，含「升级 / 绑自有 Key ↗」「刷新」；
   - 已登录 & `byok` → 显示套餐、工作区、30 天调用与 AST 省钱 Token；
   - 未登录 & 已有客户端配置 → `muted` 灰条，提示登录可查看用量与省钱统计。
2. `quick email signup flow verifies 6-digit code, signs in, and enables one-click auto apply`：
   - 点「免费邮箱注册」→ 填邮箱 + 8 位密码提交 `account_register` → 自动进入 6 位验证码步并启动倒计时 → 提交 6 位码 `account_verify_email` → 更新摘要并关闭弹窗 → 点「一键配置」调用 `account_auto_apply` 并刷新卡片状态。
3. `login Turnstile challenge degrades cleanly to web login button`：
   - `account_login` 返回 `turnstile_required` → 弹窗显示友好提示与「去网页登录 ↗」→ 点击调用 `open_account_link` 打开 `https://accounts.korvexor.cn`。
4. `key editor shows quick signup when signed out and auto-generate key when signed in`：
   - 未登录打开 `#key-editor` 显示「邮箱快速注册并自动获取」；已登录打开显示「用当前账号自动生成 Key」，点击调用 `account_auto_apply({ client })`，且手动输入 Key 路径完全保留。
5. `account logout resets banner without touching configured client cards`：
   - 点击「退出登录」调用 `account_logout`，账号条回落到状态 5，已配置的 Codex 卡片不受影响。

- [ ] **Step 2: 运行 `node --test tests/ui.mjs tests/key-state-ui.mjs` 确认新测试失败**

- [ ] **Step 3: 更新 `ui/index.html` 与 `ui/app.js`**

1. `ui/index.html`：
   - 顶栏右侧增加账号按钮（`#account-trigger`，`data-action="open_account"`）与控制台按钮（`data-action="open_console"`）；
   - `<main>` 内两张卡片上方新增 `<section id="onboarding-bar" class="onboarding-bar" data-tone="promo">`（左文案区 `#onboarding-title` + `#onboarding-sub`，右操作按钮区）；
   - `#key-editor` 表单底部新增 `.editor-account-bar`（未登录显示 `[data-action="editor_quick_register"]`，已登录显示 `[data-action="editor_auto_apply"]`）；
   - 新增 `<dialog id="account-dialog">`：
     - 未登录态：Tab 切换（注册 / 登录）、注册表单（邮箱、密码 ≥ 8 位）、6 位验证码表单（目标邮箱、6 位数字框、倒计时重发按钮、返回修改邮箱）、登录表单（邮箱、密码、Turnstile 提示卡 +「去网页登录 ↗」）；
     - 已登录态：邮箱、工作区、套餐、体验包进度/余量、30 天省钱统计、快捷按钮「打开控制台 ↗」「升级 / 绑自有 Key ↗」「刷新状态」「退出登录」。
2. `ui/app.js`：
   - 启动时并行 `refresh()`, `refreshAccount()`, `checkForUpdates()`；
   - 维护 `accountSummary`、`accountView`（`'register' | 'verify' | 'login' | 'profile'`）、`pendingEmail`、`resendCooldown` 定时器；
   - 全部新增 DOM 节点做空安全防护（兼容旧测试 fixture）；
   - `prepare_installer` 在已登录且无本地 `key_mask` 时无需先弹手动填 Key 框，直接触发中继下载（由 Rust 后端自动签发 Key）；未登录且无 Key 时仍保持原弹框体验；
   - 保持所有既有 21+ 项 UI 与状态交互行为 100% 兼容。

- [ ] **Step 4: 运行所有 Node 测试并提交**

Run: `node --test tests/ui.mjs tests/key-state-ui.mjs tests/windows-package.mjs`
Expected: 全部 PASS。

```bash
git add ui/index.html ui/app.js tests/ui.mjs tests/key-state-ui.mjs
git commit -m "feat(ui): add quick email signup dialog, 5-state onboarding bar, and auto-key apply"
```

---

### Task 6: 桌面端全量构建与回归验证

- [ ] **Step 1: 运行完整 Rust 测试套件（debug + release 检查）**

Run:
```powershell
cargo test --locked --offline --features live --all-targets
cargo check --locked --offline --release --features live --bins
```
Expected: 全部单测与集成测试 PASS，release binary 0 errors / 0 warnings。

- [ ] **Step 2: 运行完整 Node 测试套件**

Run: `node --test tests/ui.mjs tests/key-state-ui.mjs tests/windows-package.mjs`
Expected: 全部 PASS。

- [ ] **Step 3: 检查 `git status` 确保未误提交本地规划草稿**

Run: `git status --short`
Expected: 仅可能存在未跟踪的本地 `findings.md`, `progress.md`, `task_plan.md`，无遗漏改动。
