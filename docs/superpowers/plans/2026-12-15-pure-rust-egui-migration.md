# Korvexor Gateway Desktop 纯 Rust 原生（egui / eframe）迁移实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 彻底移除 `korvexor-gateway-desktop` 中的 Tauri 2、WebView2 与 `ui/` 前端，将其重构为基于 `egui` / `eframe` + 纯 Rust 无头状态机的跨平台原生桌面工具，同时 100% 保留现有业务核心、纯 Rust 在线更新与 Windows MSI / macOS DMG 原生打包。

**Architecture:** 现有核心业务库（`desktop`、`configuration`、`gateway`、`account`、`installers`、`update_policy`）保持不变，仅将 `installers/live.rs` 改为 `reqwest::blocking` 以彻底消除 Tokio 依赖。外层以 `paths.rs`、`single_instance.rs`、`account_service.rs`、`installer_jobs.rs`、`updater.rs`、`worker.rs` 替代全部 Tauri 插件和 IPC 命令，UI 拆分为无头纯 Rust `src/ui/model.rs`（`cargo test` 全覆盖单测）与极薄 `src/ui/theme.rs` + `src/ui/view.rs`（`eframe/glow` 渲染 + 系统 CJK 字体加载）。

**Tech Stack:** Rust 2024、`eframe` + `egui`（`glow` 后端）、`image`（PNG 解码）、`directories`、`single-instance`、`reqwest`（0.12 blocking + rustls-tls）、`minisign-verify`、`semver`、`flate2` + `tar`（macOS）、`winresource`（Windows）、WiX 3.14、macOS `hdiutil` + `codesign`。

---

## File Structure

- **保留并微调**
  - `src/installers/live.rs`：将 `async` `reqwest::Client` 改为 `reqwest::blocking::Client` 同步分块下载，消除 Tokio 运行时依赖。
  - `src/lib.rs`：导出 `pub mod ui`（含无条件编译的 `ui::model` 供无头测试）以及纯 Rust `desktop` 运行时子模块。
  - `Cargo.toml` / `build.rs`：移除全部 Tauri 依赖与 `tauri_build`，新增 `eframe`/`egui`/`minisign-verify`/`semver`/`directories`/`single-instance`/`image`/`winresource`/`flate2`/`tar`，并在 `build.rs` 生成编译期更新渠道常量与 Windows 资源图标。
- **新增**
  - `icons/gateway-logo.png`（迁移自 `ui/assets/gateway-logo.png`）
  - `src/desktop/paths.rs`：对齐 `com.korvexor.gateway-desktop` 的跨平台目录解析
  - `src/desktop/single_instance.rs`：跨平台单实例锁（`--credential` 之后启用）
  - `src/desktop/account_service.rs`：无 Tauri 依赖的 Sandbox/Live 账号服务调度
  - `src/desktop/installer_jobs.rs`：无 Tauri 依赖的客户端安装包下载作业状态机
  - `src/desktop/updater.rs`：纯 Rust 在线更新（`latest.json` + `minisign-verify` + trusted-comment 版本绑定 + Range/ETag 续传 + Windows MSI / macOS `.app.tar.gz` 安装）
  - `src/desktop/worker.rs`：基于 `std::thread` + `mpsc` + `AppActivity` + `egui::Context::request_repaint()` 的后台任务调度器
  - `src/ui/mod.rs`、`src/ui/model.rs`、`src/ui/theme.rs`、`src/ui/view.rs`：无头状态机、Korvexor Slate/Cyan 浅色主题与系统 CJK 字体、`eframe::App` 原生视图
  - `scripts/build-macos-bundle.sh`：纯 Shell 组装 macOS `.app`、签名、生成 `.dmg` 与 `.app.tar.gz`
- **更新打包与 CI**
  - `packaging/windows/gateway-desktop.wxs`、`scripts/build-windows-msi.ps1`、`scripts/test-windows-msi.ps1`：去 WebView2 引导器、版本号改从 `Cargo.toml` 读取
  - `scripts/desktop-preview-release.py`、`.github/workflows/macos-packages.yml`、`.github/workflows/release-preview.yml`、`README.md`、`docs/desktop-updates.md`
- **删除**
  - `ui/`、`capabilities/`、`tauri.conf.json`、`src/desktop/account_commands.rs`、`src/desktop/install_commands.rs`、`src/desktop/update_commands.rs`、`tests/ui.mjs`、`tests/key-state-ui.mjs`、`tests/windows-webview-smoke.mjs`、`tests/windows-package.mjs`

---

### Task 1: 将 `src/installers/live.rs` 改为同步 `reqwest::blocking` 并迁移 Logo 资产

**Files:**
- Modify: `src/installers/live.rs`
- Modify: `src/installers.rs`
- Move: `ui/assets/gateway-logo.png` -> `icons/gateway-logo.png`

- [ ] **Step 1: 读取 `src/installers/live.rs` 完整内容确认所有 `.await` 点**

确认 `authorization()`、`download_file()`、`download_installer()` 中的全部异步调用（`reqwest::Client`、`.send().await`、`.chunk().await`、以及 `transfer::sleep_interruptible`）。

- [ ] **Step 2: 将 `src/installers/live.rs` 切换为 `reqwest::blocking::Client` + `std::io::Read` 64KB 分块读取**

核心改动要点：
```rust
use reqwest::blocking::{Client as Http, Response};
use std::io::Read;

fn read_bounded(response: &mut Response, limit: usize) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = response.read(&mut buf).map_err(|_| "Gateway 下载授权响应无效")?;
        if n == 0 {
            break;
        }
        if body.len() + n > limit {
            return Err("Gateway 下载授权响应无效".into());
        }
        body.extend_from_slice(&buf[..n]);
    }
    Ok(body)
}
```
在流式下载循环中用 `let mut buf = [0u8; 65536]; match response.read(&mut buf)` 替代 `response.chunk().await`，每次读块前检查 `cancel.load(Ordering::Acquire)` 与 `deadline`，保持断点续传、Range 校验、Token 续期与 `MAX_INSTALLER_BYTES` 限制语义完全不变。将 `pub fn download_installer(...)` 改为同步函数。

- [ ] **Step 3: 复制 `ui/assets/gateway-logo.png` 到 `icons/gateway-logo.png`**

```powershell
Copy-Item 'ui/assets/gateway-logo.png' 'icons/gateway-logo.png' -Force
```

- [ ] **Step 4: 同步调整 `src/desktop/install_commands.rs` 中对 `download_installer` 的调用（临时保持编译通过）并运行核心单测**

Run: `cargo test --locked --all-targets`
Expected: PASS（所有现有测试绿色通过）。

- [ ] **Step 5: Commit**

```bash
git add src/installers/live.rs src/installers.rs src/desktop/install_commands.rs icons/gateway-logo.png
git commit -m "refactor(installers): switch live downloader to reqwest::blocking and stage png icon"
```

---

### Task 2: 更新 `Cargo.toml` 与 `build.rs`（移除 Tauri，接入 `eframe` / `egui` / `minisign-verify` / `winresource`）

**Files:**
- Modify: `Cargo.toml`
- Modify: `build.rs`
- Modify: `src/lib.rs`

- [ ] **Step 1: 更新 `Cargo.toml` 依赖与 feature 定义**

```toml
[package]
name = "korvexor-gateway-desktop"
version = "0.2.0"
edition = "2024"

[lib]
name = "gateway_desktop"

[features]
desktop = [
  "dep:directories",
  "dep:eframe",
  "dep:egui",
  "dep:image",
  "dep:open",
  "dep:single-instance",
]
live = [
  "desktop",
  "dep:flate2",
  "dep:keyring",
  "dep:minisign-verify",
  "dep:plist",
  "dep:reqwest",
  "dep:semver",
  "dep:tar",
  "dep:winreg",
]

[dependencies]
fs2 = "0.4"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sha2 = "0.11"
tempfile = "3"
toml_edit = "0.23"
url = "2.5"
zip = { version = "9.9", default-features = false, features = ["deflate-flate2-zlib-rs"] }

directories = { version = "6", optional = true }
eframe = { version = "0.31", default-features = false, features = ["glow", "default_fonts", "accesskit"], optional = true }
egui = { version = "0.31", optional = true }
image = { version = "0.25", default-features = false, features = ["png"], optional = true }
open = { version = "5", optional = true }
single-instance = { version = "0.3", optional = true }

[target.'cfg(target_os = "macos")'.dependencies]
flate2 = { version = "1", optional = true }
keyring = { version = "3.6", features = ["apple-native"], optional = true }
plist = { version = "1", optional = true }
tar = { version = "0.4", optional = true }

[target.'cfg(windows)'.dependencies]
keyring = { version = "3.6", features = ["windows-native"], optional = true }
winreg = { version = "0.56", optional = true }

[target.'cfg(any(windows, target_os = "macos"))'.dependencies]
minisign-verify = { version = "0.2", optional = true }
reqwest = { version = "0.12", default-features = false, features = ["blocking", "rustls-tls"], optional = true }
semver = { version = "1", optional = true }

[build-dependencies]
serde_json = "1"

[target.'cfg(windows)'.build-dependencies]
winresource = "0.1"
```

- [ ] **Step 2: 编写纯 Rust `build.rs`（编译期注入更新渠道常量 + Windows 图标资源）**

```rust
use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=KORVEXOR_UPDATE_ENDPOINT");
    println!("cargo:rerun-if-env-changed=KORVEXOR_UPDATE_PUBKEY");
    println!("cargo:rerun-if-env-changed=TAURI_CONFIG");
    println!("cargo:rerun-if-changed=icons/gateway-logo.ico");

    let (endpoint, pubkey) = resolve_update_channel();
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR missing"));
    let generated = format!(
        "pub const UPDATE_ENDPOINT: &str = {:?};\npub const UPDATE_PUBKEY: &str = {:?};\n",
        endpoint, pubkey
    );
    fs::write(out_dir.join("update_channel.rs"), generated)
        .expect("failed to write update_channel.rs");

    #[cfg(windows)]
    if env::var("CARGO_CFG_WINDOWS").is_ok() && env::var("CARGO_FEATURE_DESKTOP").is_ok() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/gateway-logo.ico");
        res.set("ProductName", "Korvexor Gateway");
        res.set("FileDescription", "Korvexor Gateway Desktop");
        res.set("CompanyName", "Korvexor");
        res.compile().expect("failed to compile Windows icon resource");
    }
}

fn resolve_update_channel() -> (String, String) {
    let direct_endpoint = env::var("KORVEXOR_UPDATE_ENDPOINT").unwrap_or_default();
    let direct_pubkey = env::var("KORVEXOR_UPDATE_PUBKEY").unwrap_or_default();
    if !direct_endpoint.trim().is_empty() && !direct_pubkey.trim().is_empty() {
        return (direct_endpoint.trim().to_string(), direct_pubkey.trim().to_string());
    }
    if let Ok(raw) = env::var("TAURI_CONFIG")
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(updater) = json.pointer("/plugins/updater")
    {
        let require_signed = updater
            .get("requireSignedVersion")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let pubkey = updater
            .get("pubkey")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let endpoints = updater
            .get("endpoints")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::trim))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if require_signed && !pubkey.is_empty() && endpoints.len() == 1 {
            return (endpoints[0].to_string(), pubkey.to_string());
        }
    }
    (String::new(), String::new())
}
```

- [ ] **Step 3: 暂时将 `src/bin/korvexor-gateway-desktop.rs` 替换为可编译的最小骨架（待 Task 6 接入完整 UI）并拉取更新 `Cargo.lock`**

Run: `cargo check --lib` 与 `cargo check --features live --tests`
Expected: `Cargo.lock` 更新成功且无 Tauri 依赖残留。

- [ ] **Step 4: Commit**

```bash
git add Cargo.toml Cargo.lock build.rs src/lib.rs src/bin/korvexor-gateway-desktop.rs
git commit -m "chore: replace Tauri dependencies with egui/eframe and pure Rust build script"
```

---

### Task 3: 实现纯 Rust 平台运行时（`paths.rs`、`single_instance.rs`、`account_service.rs`、`installer_jobs.rs`）

**Files:**
- Create: `src/desktop/paths.rs`
- Create: `src/desktop/single_instance.rs`
- Create: `src/desktop/account_service.rs`
- Create: `src/desktop/installer_jobs.rs`
- Delete: `src/desktop/account_commands.rs`
- Delete: `src/desktop/install_commands.rs`
- Modify: `src/desktop.rs`

- [ ] **Step 1: 为 `paths.rs` 与 `installer_jobs.rs` 编写单元测试**

在 `src/desktop/paths.rs` 的 `#[cfg(test)] mod tests` 中验证：
- `resolve_app_data_dir_for_windows(Path::new(r"C:\Users\Alice\AppData\Local"))` 返回 `C:\Users\Alice\AppData\Local\com.korvexor.gateway-desktop`；
- `resolve_app_data_dir_for_macos(Path::new("/Users/alice"))` 返回 `/Users/alice/Library/Application Support/com.korvexor.gateway-desktop`。
在 `src/desktop/installer_jobs.rs` 中测试：
- `InstallerJobs::ensure_update_safe()` 在 `downloading`/`authorizing`/`verifying` 时返回 `Err("请先等待客户端下载完成")`；
- `InstallerJobs::cancel()` 置位原子取消标志并将消息更新为 `"正在取消下载"`；
- `InstallerJobs::progress()` 在无进行中任务时能发现磁盘已保存的最新安装包并返回 `phase = "ready"`。

- [ ] **Step 2: 实现 `src/desktop/paths.rs`**

导出 `home_dir() -> Result<PathBuf, String>`、`app_data_dir() -> Result<PathBuf, String>`、`app_local_data_dir() -> Result<PathBuf, String>`、`download_dir() -> Result<PathBuf, String>`，严格对齐 `com.korvexor.gateway-desktop`。

- [ ] **Step 3: 实现 `src/desktop/single_instance.rs`**

使用 `single_instance::SingleInstance::new("com.korvexor.gateway-desktop.single-instance")`，提供 `InstanceGuard::acquire() -> Option<InstanceGuard>`（持有直到进程退出；已有实例运行时返回 `None`）。

- [ ] **Step 4: 实现 `src/desktop/account_service.rs` 与 `src/desktop/installer_jobs.rs`**

去除所有 `tauri::State` / `#[tauri::command]` / `tauri::async_runtime`，提供纯同步 Rust 方法：
- `AccountRuntime`：`summary`、`register`、`verify_email`、`resend_code`、`login`、`logout`、`auto_apply`、`resolve_live_download_key`、`open_account_link`。
- `InstallerJobs`：`progress`、`cancel`、`prepare`（接受进度回调 `impl Fn(InstallProgress) + Send + 'static`）、`open`、`ensure_update_safe`。

- [ ] **Step 5: 删除 `account_commands.rs` 与 `install_commands.rs`，运行测试**

Run: `cargo test --locked --features desktop --all-targets`
Expected: PASS。

- [ ] **Step 6: Commit**

```bash
git add src/desktop/paths.rs src/desktop/single_instance.rs src/desktop/account_service.rs src/desktop/installer_jobs.rs src/desktop.rs
git rm src/desktop/account_commands.rs src/desktop/install_commands.rs
git commit -m "feat(desktop): add pure Rust paths, single-instance, account runtime, and installer jobs"
```

---

### Task 4: 实现纯 Rust 在线更新模块（`src/desktop/updater.rs`）

**Files:**
- Create: `src/desktop/updater.rs`
- Delete: `src/desktop/update_commands.rs`
- Modify: `src/desktop/update_policy.rs`
- Modify: `src/desktop.rs`

- [ ] **Step 1: 为 `updater.rs` 编写先失败的单元测试**

覆盖全部关键安全边界：
1. `parse_manifest_extracts_platform_entry`：正确解析 `latest.json` 中当前平台（`windows-x86_64` / `darwin-aarch64` / `darwin-x86_64`）的 `version`、`url`、`signature`。
2. `rejects_same_or_older_semver_version`：当 `remote <= current`（如 `0.2.0` vs `0.2.0` 或 `0.1.9` vs `0.2.0`）返回 `Ok(None)`（不提示更新，禁止降级）。
3. `verify_minisign_checks_signature_and_signed_version`：
   - 使用真实 Ed25519/minisign 测试密钥对签发有效 `.sig`（trusted comment 含 `version:0.3.0`）→ 验证通过；
   - 篡改 1 字节 payload → 返回 `Err("更新包签名校验失败，已停止更新")`；
   - trusted comment 版本为 `0.2.9` 与清单 `0.3.0` 不符 → 拒收；
   - 缺少版本声明 → 拒收；
   - 替换错误公钥 → 拒收。
4. `extract_signed_version_supports_tauri_comment_formats`：验证支持 `version:1.2.3` 与 `file:korvexor-gateway-desktop-1.2.3-windows-x64.msi` 等 Tauri signer 产出的 trusted comment 格式。
5. `prune_old_update_logs_keeps_latest_ten`：在临时目录写入 12 个 `update-*.log` 与 1 个无关文件，清理后仅保留最新 10 个且不删无关文件。

- [ ] **Step 2: 实现 `src/desktop/updater.rs`**

包含：
- `include!(concat!(env!("OUT_DIR"), "/update_channel.rs"));`
- `UpdateStatus { state, version, message }`、`UpdateProgress { phase, downloaded, total }`、`PendingUpdate { version, download_url, signature }`
- `UpdateChannel::from_compiled()`：校验 `UPDATE_ENDPOINT`（通过 `update_policy::is_manifest`）与 `UPDATE_PUBKEY`（`minisign_verify::PublicKey::from_base64` 或原文 `from_box` 解析）均有效才启用；
- `check_update(current_version)`：请求 `latest.json`（HTTP 204 → 无更新，HTTP 200 → 解析 + SemVer 比较 + `artifact_matches` 校验）；
- `download_resumable(update, cancel, on_progress)`：复用 `reqwest::blocking::Client` + `update_policy::validate_update_response` + `MAX_UPDATE_BYTES` + Range/If-Range 断点续传 + 退避重试 + 实时进度回调；
- `verify_signature(pubkey, expected_version, signature_b64, bytes)`：支持 Tauri base64 外包格式的 `.sig` 与原始 minisign 文本，校验签名并强制核对 trusted comment 中的签名版本等于 `expected_version`；
- `install_update(executable, update, bytes, log_dir)`：
  - `#[cfg(windows)]`：写入私有目录 `%LOCALAPPDATA%\com.korvexor.gateway-desktop\updates\korvexor-gateway-desktop-{ver}.msi`，执行 `msiexec /i <msi> /passive REBOOT=ReallySuppress /L*V! <log>`；
  - `#[cfg(target_os = "macos")]`：安全解压 `.app.tar.gz`（拒绝 `..`/绝对路径/越界符号链接）→ 校验 `Info.plist` 标识与版本 → 原子切换 `.app`（保留 `.backup` 失败自动回滚）→ `open -n <app>`。

- [ ] **Step 3: 运行 `updater` 单测与全量测试**

Run: `cargo test --locked --features live --all-targets`
Expected: PASS（含全部 minisign 验签、降级拒绝、Range 续传测试）。

- [ ] **Step 4: Commit**

```bash
git add src/desktop/updater.rs src/desktop/update_policy.rs src/desktop.rs
git rm src/desktop/update_commands.rs
git commit -m "feat(updater): implement pure Rust minisign-verified resumable updater"
```

---

### Task 5: 实现纯 Rust 无头 UI 状态机（`src/ui/model.rs`）与完整单测套件

**Files:**
- Create: `src/ui/mod.rs`
- Create: `src/ui/model.rs`
- Modify: `src/lib.rs`

- [ ] **Step 1: 创建 `src/ui/model.rs` 完整状态数据结构与纯函数规则**

精确 1:1 映射 `ui/app.js` 的全部状态与文案逻辑：
- `AppModel` 字段：`sandbox`、`app_version`、`clients: [ClientState; 2]`、`account: AccountSummary`、`installs: [Option<InstallProgress>; 2]`、`notes: [Option<ClientNote>; 2]`、`busy`、`account_loading`、`checking_update`、`updating`、`update_phase`、`update_version`、`update_status`、`global_status`、`active_dialog: Option<ActiveDialog>`、`resend_seconds: u32`。
- `OnboardingTone`（`Promo` / `Muted` / `Active` / `Warn`）+ `OnboardingAction` + `OnboardingView`，实现 `resolve_onboarding(&self) -> OnboardingView`（完整覆盖 5 态逻辑：未登录推广 / 本地 Key 提示 / 体验包活跃 / 体验额度耗尽或待设置 / 正常套餐或降级基础模式）。
- `ClientCardView` + `client_card_view(&self, client: Client) -> ClientCardView`：精确计算状态徽章（`配置待完成`/`等待导入`/`等待确认恢复`/`恢复待完成`/`配置冲突`/`待重启`/`配置需检查`/`已配置`/`未配置`/`未安装`）、徽章色调、脱敏凭据、`Auto` 模型标签、各按钮文案与启用/隐藏状态、底部提示（含下载百分比 `XX%`）。
- 表单校验纯函数：`validate_register(email, password)`、`validate_verify_code(code)`、`validate_login(email, password)`、`validate_key_submit(key, has_saved_key)`。
- 状态转换方法：`apply_status(Status)`、`apply_account_summary(AccountSummary)`、`open_key_editor(client, mode)`、`open_account_dialog(tab)`、`open_status_dialog(...)`、`apply_update_status(...)`、`apply_update_progress(...)`、`tick_resend_countdown()`。

- [ ] **Step 2: 在 `src/ui/model.rs` 编写全面的无头单元测试（替代 `tests/ui.mjs` 与 `tests/key-state-ui.mjs`）**

至少覆盖以下 12 个核心测试场景：
1. 未登录且无本地配置 → `Promo` 态（「免费邮箱注册」+「登录」）；
2. 未登录但已有本地 Key → `Muted` 态（「登录 / 注册」）；
3. 已登录 `trial` 态且有未配置客户端 → `Active` 态主按钮为「一键配置」；
4. 已登录 `trial` 态且均已配置 → `Active` 态主按钮为「控制台 ↗」；
5. 体验额度耗尽（`trial_exhausted = true`）或 `setup_required` → `Warn` 态引导「升级 / 绑自有 Key ↗」；
6. 降级基础模式（`degraded = true`）→ 显示「基础模式」文案且允许一键配置；
7. 客户端状态徽章优先级（`import_pending` > `restart_state = pending` > `error` > `configured` > `installed`）；
8. 客户端按钮禁用矩阵（未安装禁用 `apply`/`restart`、无 Key 禁用 `test_inference`、沙箱禁用 `prepare_installer`、`busy` 全局锁定）；
9. 已保存 Key 时编辑弹窗允许留空提交且按钮文案为「修改配置」；
10. 下载中显示百分比与「取消下载」，下载就绪显示「打开文件夹」；
11. 账号弹窗流转（注册 → 邮箱已存在提示 → 切登录；注册成功 → 6 位验证码 + 60s 倒计时；登录触发 Turnstile → 展示「去网页登录 ↗」；已登录自动落个人资料页与体验包余量百分比）；
12. 在线更新状态流转（发现新版本展示「更新」按钮 → 下载中展示「取消更新」与百分比 → 安装中隐藏取消按钮）。

- [ ] **Step 3: 运行无头 UI 状态机单测**

Run: `cargo test --locked ui::model`
Expected: PASS（12+ 测试全部绿色通过）。

- [ ] **Step 4: Commit**

```bash
git add src/ui/mod.rs src/ui/model.rs src/lib.rs
git commit -m "feat(ui): add headless Rust AppModel state machine with full unit tests"
```

---

### Task 6: 实现原生 `egui` / `eframe` 视图、主题字体、后台 Worker 与二进制入口

**Files:**
- Create: `src/ui/theme.rs`
- Create: `src/ui/view.rs`
- Create: `src/desktop/worker.rs`
- Modify: `src/ui/mod.rs`
- Modify: `src/bin/korvexor-gateway-desktop.rs`

- [ ] **Step 1: 实现 `src/ui/theme.rs`**

- 定义 Korvexor 浅色配色常量结构体 `Palette`（精确对齐 `#f8fafc`、`#ffffff`、`#f1f5f9`、`#0f172a`、`#64748b`、`#0e7490`、`#155e75`、`#ecfeff`、`#a5f3fc`、`#e2e8f0` 与语义成功/警告/错误色）；
- `configure_visuals(ctx: &egui::Context)`：设置浅色 `Visuals`、圆角、控件间距与焦点描边；
- `configure_fonts(ctx: &egui::Context)`：按平台探测系统 CJK 字体（Windows `msyh.ttc` / `simhei.ttf` / `simsun.ttc`，macOS `PingFang.ttc` / `Hiragino Sans GB.ttc` / `STHeiti Light.ttc`）并追加到 `FontFamily::Proportional` 尾部；
- `load_window_icon() -> egui::IconData` 与 `load_logo_texture(ctx: &egui::Context)`：解码内嵌 `include_bytes!("../../icons/gateway-logo.png")`。

- [ ] **Step 2: 实现 `src/desktop/worker.rs`**

- 定义 `AppActivity(Arc<AtomicBool>)` + `ActivityGuard`（Drop 自动释放）；
- 定义 `WorkerCommand` 枚举（`RefreshStatus`、`OperateClient`、`RefreshAccount`、`Register`、`VerifyEmail`、`ResendCode`、`Login`、`Logout`、`AutoApply`、`PrepareInstaller`、`CancelInstaller`、`OpenInstaller`、`HydrateInstallers`、`CheckUpdate`、`InstallUpdate`、`CancelUpdate`、`OpenExternalUrl`）；
- 定义 `AppEvent` 枚举回传所有结果与流式进度（`StatusLoaded`、`ClientActionDone`、`AccountLoaded`、`RegisterDone`、`VerifyDone`、`ResendDone`、`LoginDone`、`LogoutDone`、`AutoApplyDone`、`InstallerProgress`、`UpdateChecked`、`UpdateProgress`、`UpdateFinished`、`UpdateError`、`RequestExit`、`ToastError`）；
- 所有耗时命令在 `std::thread::spawn` 执行，通过 `mpsc::Sender<AppEvent>` 发送并调用 `ctx.request_repaint()`；关闭时若 `AppActivity::in_progress()` 返回 `true`，由视图层阻止退出。

- [ ] **Step 3: 实现 `src/ui/view.rs`（`GatewayApp: eframe::App`）**

- `update(&mut self, ctx, _frame)` 每帧：
  1. 排空 `mpsc::Receiver<AppEvent>` 更新 `AppModel`；
  2. 处理关闭拦截（`close_requested` 且 `worker.in_progress()` → `ViewportCommand::CancelClose` + 状态栏提示）；
  3. 驱动 1 秒倒计时刷新（`resend_seconds > 0` 时调用 `ctx.request_repaint_after(Duration::from_secs(1))`）；
  4. 绘制顶栏（Logo + 标题拖拽区 + 账号胶囊 + 控制台/官网 + 版本/更新 + 最小化/关闭）；
  5. 绘制中心面板（5 态引导条 + Codex 与 Claude Desktop 卡片 + 底部状态栏）；
  6. 若 `model.active_dialog` 非空，绘制半透明模态遮罩与对应居中弹窗（API Key 编辑 / 账号注册-验证-登录-资料 / 客户端状态-手动导入-二次确认）。

- [ ] **Step 4: 重写 `src/bin/korvexor-gateway-desktop.rs`**

完整流程：
1. `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`
2. 在 live release 下最先拦截 `--credential codex|claude` 并返回退出码（不初始化单实例锁与 GUI）；
3. 获取 `InstanceGuard::acquire()`（已有实例运行则退出）；
4. 通过 `bundled_executable()` + `paths::home_dir()` + `paths::app_data_dir()` 初始化 `Desktop::installed(...)` 或回退 `Desktop::sandbox()`；
5. 启动 `eframe::run_native("Korvexor Gateway", options, ...)`（`760×560`、无边框、不可缩放、窗口图标、注入主题与字体、启动后自动触发首轮状态/账号/已下载安装包/更新检查）。

- [ ] **Step 5: 编译并测试全部 feature 组合**

Run:
```powershell
cargo test --locked --all-targets
cargo test --locked --features desktop --all-targets
cargo test --locked --features live --all-targets
cargo build --locked --release --features live
```
Expected: 全部编译与测试通过，零 warning / 零 error。

- [ ] **Step 6: Commit**

```bash
git add src/ui/ src/desktop/worker.rs src/bin/korvexor-gateway-desktop.rs
git commit -m "feat(desktop): implement native egui/eframe UI, Korvexor theme, CJK fonts, and worker runtime"
```

---

### Task 7: 改造 Windows MSI / macOS 原生打包、更新 CI 与文档，彻底清理旧 Tauri 文件

**Files:**
- Modify: `packaging/windows/gateway-desktop.wxs`
- Modify: `scripts/build-windows-msi.ps1`
- Modify: `scripts/test-windows-msi.ps1`
- Modify: `scripts/desktop-preview-release.py`
- Create: `scripts/build-macos-bundle.sh`
- Modify: `.github/workflows/macos-packages.yml`
- Modify: `.github/workflows/release-preview.yml`
- Modify: `README.md`
- Modify: `docs/desktop-updates.md`
- Delete: `ui/`, `capabilities/`, `tauri.conf.json`, `tests/ui.mjs`, `tests/key-state-ui.mjs`, `tests/windows-webview-smoke.mjs`, `tests/windows-package.mjs`

- [ ] **Step 1: 更新 `packaging/windows/gateway-desktop.wxs` 移除 WebView2 依赖**

删除 `WEBVIEW2_MACHINE`、`WebView2Bootstrapper`、`InstallWebView2` 相关条目；保留 `UpgradeCode`、`GatewayDataActions`（卸载清理用户数据与历史 `EBWebView`）、注册表键与快捷方式。

- [ ] **Step 2: 更新 `scripts/build-windows-msi.ps1` 与 `scripts/test-windows-msi.ps1`**

- `build-windows-msi.ps1`：从 `cargo metadata` 解析 `version`，移除 `MicrosoftEdgeWebview2Setup.exe` 下载/验签与 `-dWebView2Bootstrapper` 参数；
- `test-windows-msi.ps1`：移除 `WEBVIEW2_USER_DATA_FOLDER` 和 `windows-webview-smoke.mjs`，改为校验 MSI 不包含 `InstallWebView2` / `WebView2Bootstrapper`，并校验 `--credential invalid` 返回退出码 `2` 及沙箱副本正常启动存活。

- [ ] **Step 3: 新增 `scripts/build-macos-bundle.sh` 并更新 macOS/Preview CI 与 `scripts/desktop-preview-release.py`**

- `scripts/build-macos-bundle.sh`：构建 `--release --features live --target "$TARGET"`，生成 `Korvexor Gateway.app`（`Info.plist` + 二进制 + `icons/gateway-logo.icns`），执行 `codesign`、`hdiutil create` 生成 DMG、`tar -czf` 生成 `.app.tar.gz`；
- `.github/workflows/macos-packages.yml` & `.github/workflows/release-preview.yml`：移除 Node.js、`@tauri-apps/cli` 与 `node --test`，统一改跑 `cargo test --locked --features live --all-targets` 与 `scripts/build-macos-bundle.sh`；
- `scripts/desktop-preview-release.py`：改为解析 `Cargo.toml` 版本号。

- [ ] **Step 4: 删除全部旧 Tauri 文件并更新 `README.md` 与 `docs/desktop-updates.md`**

```bash
git rm -r ui capabilities tauri.conf.json tests/ui.mjs tests/key-state-ui.mjs tests/windows-webview-smoke.mjs tests/windows-package.mjs
```
同步更新 `README.md` 与 `docs/desktop-updates.md`（纯 Rust 原生架构说明、无 WebView2 说明、纯 Rust `KORVEXOR_UPDATE_ENDPOINT`/`KORVEXOR_UPDATE_PUBKEY` 渠道注入说明）。

- [ ] **Step 5: Commit**

```bash
git add -A
git commit -m "chore(packaging): remove Tauri/WebView2 and switch Windows MSI & macOS DMG to pure Rust packaging"
```

---

### Task 8: 全量端到端验证（纯 Rust 测试 + Windows 沙箱运行 + 本地 MSI 打包核验）

**Files:**
- Verify only (fix any issues discovered)

- [ ] **Step 1: 全量 Rust 测试与 Clippy 检查**

```powershell
cargo test --locked --all-targets
cargo test --locked --features desktop --all-targets
cargo test --locked --features live --all-targets
cargo clippy --locked --features live --all-targets -- -D warnings
```
Expected: 全部 0 失败、0 告警。

- [ ] **Step 2: 核验无 Tauri / WebView2 残留**

```powershell
git grep -i "tauri\|webview2" -- Cargo.toml src/ packaging/windows/gateway-desktop.wxs scripts/build-windows-msi.ps1 .github/
```
Expected: 仅 `build.rs` 中保留 `TAURI_CONFIG` 兼容回退与历史兼容注释，无任何 Tauri crate、CLI 或 WebView2 引导器残留。

- [ ] **Step 3: 核验 Release 二进制 `--credential` 契约与本地 Windows MSI 构建**

```powershell
cargo build --locked --release --features live
& target/release/korvexor-gateway-desktop.exe --credential invalid
# Expected: exit code 2
./scripts/build-windows-msi.ps1 -LocalBuild
```
Expected: 本地 MSI 成功生成到 `releases/windows/<version>/`，体积显著减小且不含 WebView2 引导器。

- [ ] **Step 4: 汇报验证结果并确认是否启动沙箱窗口实看或合并提交**
