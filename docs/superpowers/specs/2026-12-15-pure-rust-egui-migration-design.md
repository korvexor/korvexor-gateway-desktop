# Korvexor Gateway Desktop 纯 Rust 原生（egui / eframe）迁移设计

- **日期**：2026-12-15
- **目标仓库**：`korvexor-gateway-desktop`（分支 `feat/pure-rust-egui`）
- **决策来源**：采用 **方案 A（`egui` / `eframe` + 纯 Rust 无头 `AppModel` 分层）**，一步到位彻底移除 Tauri 2、WebView2 及 `ui/` 前端，完整保留纯 Rust 在线更新与 Windows MSI / macOS DMG 原生打包。

---

## 1. 目标与非目标

### 目标
1. **彻底移除 Tauri 2 与 WebView2**：不再依赖 `tauri`、`tauri-build`、`tauri-plugin-single-instance`、`tauri-plugin-updater`、`@tauri-apps/cli`、`MicrosoftEdgeWebview2Setup.exe` 及前端 `ui/`（HTML/CSS/JS）。
2. **保持业务核心零重写、零回归**：原样复用 `src/desktop.rs`、`src/configuration.rs`、`src/gateway.rs`、`src/account/`、`src/installers/`、`src/desktop/update_policy.rs` 全部逻辑与单测。
3. **最快落地、极低维护成本**：使用 `eframe`（`glow` 后端）+ `egui` 作为极薄渲染层，把全部交互状态机抽离到不依赖 GUI 的纯 Rust `ui::model` 模块中，通过 `cargo test` 实现无头全覆盖单测。
4. **100% 协议与数据兼容**：
   - 保留 `--credential codex|claude` CLI 凭据助手模式与退出码契约；
   - 保留现有本地数据目录（Windows `%LOCALAPPDATA%\com.korvexor.gateway-desktop`、macOS `~/Library/Application Support/com.korvexor.gateway-desktop`）、系统钥匙串槽位及 Windows HKLM 安装路径校验；
   - 纯 Rust 在线更新与现有 `docs/desktop-updates.md` 清单格式、`minisign` `.sig` 签名及 Range/ETag 断点续传完全兼容；
   - Windows MSI 保留 `UpgradeCode` 与卸载清理 CustomAction（含历史 `EBWebView` 残余清理），老版本用户可直接覆盖升级。

### 非目标
- 不重做现有产品流程或新增业务接口（保留现有 2 客户端卡片、5 态引导条、3 弹窗的完整功能）。
- 不引入 `tokio` 或重型 Web/CSS 渲染引擎。
- 不打包大型中文字体文件（采用系统自带中文字体探测回退）。

---

## 2. 整体架构与模块边界

```
src/
├── lib.rs                          # 导出核心业务库 + 纯 Rust UI 状态机（供 cargo test 无头测试）
├── configuration.rs                # （保留）Codex / Claude 配置读写与恢复
├── gateway.rs                      # （保留）Gateway Key 校验与模型目录评估
├── process_output.rs               # （保留）子进程输出规范化
├── account.rs / account/{live,service}.rs     # （保留）账号注册/验证/登录/自动建 Key
├── installers.rs / installers/*.rs            # （保留）受控客户端安装包下载与验签
├── desktop.rs                      # （保留）Desktop 核心事务状态机与平台驱动
├── desktop/
│   ├── credentials.rs              # （保留）Windows 凭据管理器 / macOS 钥匙串
│   ├── windows.rs / windows.ps1 / windows_policy.rs  # （保留）Windows 客户端检测与策略
│   ├── macos.rs                    # （保留）macOS 客户端检测与导入
│   ├── update_policy.rs            # （保留）更新 URL 白名单与 HTTP Range 校验
│   ├── paths.rs                    # （新增）跨平台目录解析（替代 tauri::AppHandle::path）
│   ├── single_instance.rs          # （新增）跨平台单实例互斥锁（替代 tauri-plugin-single-instance）
│   ├── installer_jobs.rs           # （新增，重构自 install_commands.rs）无 Tauri 依赖的下载作业管理
│   ├── account_service.rs          # （新增，重构自 account_commands.rs）Sandbox/Live 账号调度与自动应用
│   ├── updater.rs                  # （新增，重构自 update_commands.rs）纯 Rust 在线更新（minisign + Range + 安装）
│   └── worker.rs                   # （新增）后台线程调度器（mpsc + AppActivity + request_repaint）
├── ui/                             # （新增，feature = "desktop" 下编译视图；model 无条件编译以支持全量单测）
│   ├── mod.rs
│   ├── model.rs                    # 无头状态机（5 态引导条、卡片按钮矩阵、3 弹窗状态、表单校验、文案映射）
│   ├── theme.rs                    # Korvexor 浅色 Slate/Cyan 主题 + 系统 CJK 字体加载
│   └── view.rs                     # eframe::App 实现：无边框标题栏、主页面、3 个模态弹窗
└── bin/
    └── korvexor-gateway-desktop.rs # 入口：--credential 拦截 → 单实例检查 → Desktop/Worker 初始化 → eframe::run_native
```

### 依赖变更（`Cargo.toml`）
- **移除**：`tauri`、`tauri-build`、`tauri-plugin-single-instance`、`tauri-plugin-updater`、`reqwest-updater`。
- **新增**：
  - `desktop` feature：`eframe`（`default-features = false`, `features = ["glow", "default_fonts", "accesskit"]`）、`egui`、`image`（仅 `png` feature，用于解码内嵌 `gateway-logo.png` 为窗口图标与标题栏 Logo）、`directories`（平台目录解析）、`single-instance`（单实例锁）、`open`（保留）。
  - `live` feature：`minisign-verify`（校验在线更新 `.sig` 签名）、`semver`（严格禁止更新降级）、`flate2` + `tar`（仅 `target_os = "macos"` 解压 `.app.tar.gz`）、保留 `keyring` / `plist` / `reqwest`（0.12 blocking + rustls-tls） / `winreg`。
  - `build-dependencies`：`winresource`（仅 Windows 目标编译时嵌入 `icons/gateway-logo.ico` 与版本元数据）。

---

## 3. 原生运行时层设计

### 3.1 路径解析（`src/desktop/paths.rs`）
严格对齐原 Tauri `identifier = "com.korvexor.gateway-desktop"` 的目录约定，确保无缝升级与卸载清理兼容：
- `home_dir()`：Windows 读 `USERPROFILE`，macOS 读 `HOME`（回退 `directories::UserDirs::home_dir()`）。
- `app_data_dir()` / `app_local_data_dir()`：
  - Windows：`%LOCALAPPDATA%\com.korvexor.gateway-desktop`
  - macOS：`~/Library/Application Support/com.korvexor.gateway-desktop`
- `download_dir()`：`directories::UserDirs::download_dir()`（Windows `%USERPROFILE%\Downloads`，macOS `~/Downloads`）。

### 3.2 单实例（`src/desktop/single_instance.rs`）
- 启动 GUI 前（**在 `--credential` 模式之后**，确保凭据助手子进程不被单实例锁阻塞！）尝试获取名为 `com.korvexor.gateway-desktop.single-instance` 的平台互斥锁（Windows 命名 Mutex / macOS `flock`）。
- 若已有实例运行：直接安静退出（Windows 上可选通过 `FindWindowW` 尝试唤醒已有主窗口并置顶，失败不报错），确保同一用户不会同时运行两个桌面控制台窗口。

### 3.3 后台并发与事件循环（`src/desktop/worker.rs`）
- 现有业务库全部是同步阻塞 API，无需引入 `tokio`。
- `Worker` 持有 `Arc<Mutex<Desktop>>`、`AccountRuntime`、`InstallerJobs`、`UpdateRuntime`、`AppActivity`（原子布尔锁）与 `mpsc::Sender<AppEvent>` + `egui::Context`。
- UI 派发任意耗时命令（检测状态、配置网关、恢复配置、重启、连接测试、注册/验证码/登录/登出/自动建 Key、下载客户端、检查/安装更新）时：
  1. `Worker` 通过 `std::thread::spawn` 执行；
  2. 写配置/安装更新等互斥操作先获取 `AppActivity::begin()` 守卫，冲突时立刻回传 `"请等待当前操作完成"`；
  3. 后台线程通过 `tx.send(AppEvent::...)` 回传结果或流式进度，并调用 `ctx.request_repaint()` 立即唤醒 UI 刷新。
- 主窗口关闭时检查 `AppActivity::in_progress()`：若存在进行中的写配置/更新，调用 `ctx.send_viewport_cmd(ViewportCommand::CancelClose)` 阻止关闭并提示用户等待。

---

## 4. UI 双层架构与视觉规范

### 4.1 无头状态机（`src/ui/model.rs`）
完全不依赖 `egui`，可在 `cargo test` 中无窗口直接测试，覆盖原 `ui/app.js` 的全部业务规则：
- **主状态**：`sandbox: bool`、`clients: [ClientView; 2]`、`account: Option<AccountSummary>`、`installers: [Option<InstallProgress>; 2]`、`update: UpdateBannerState`、`global_status: Option<StatusBanner>`、`busy: bool`。
- **5 态引导条计算（`compute_onboarding(&self) -> OnboardingState`）**：
  1. 未登录 + 未配置客户端 → 推广态（引导「免费注册领体验包」/「已有账号登录」）；
  2. 已登录 + 有未配置客户端 → 自动配置态（引导「一键配置网关」）；
  3. 已登录 + 体验包余量偏低 → 余量提醒态（显示剩余额度 +「前往控制台」）；
  4. 已登录 + 体验包耗尽 → 升级引导态（引导「升级或绑定自有 Key」）；
  5. 全部就绪且无告警 → 折叠/简洁就绪态。
- **客户端卡片按钮规则（`client_actions_enabled(&self, client)`）**：精确映射 `installed`、`configured`、`automatic`、`configuration_state`、`restart_state` 与下载进行态，决定 `配置网关/修改配置`、`连接测试`、`重启应用`、`恢复配置`、`下载`、`取消下载`、`打开文件夹` 的显示与禁用状态。
- **3 个模态弹窗状态机（`ActiveDialog`）**：
  - `KeyEditor { client, key_input, error }`：空值校验（已保存 Key 允许留空复用）、快捷跳转注册或一键自动生成 Key；
  - `Account(AccountDialogState)`：
    - `Register { email, password, email_exists, error }`（邮箱格式与密码 ≥8 位校验）；
    - `Verify { email, code, cooldown_until, error }`（6 位纯数字校验 + 60 秒重发倒计时）；
    - `Login { email, password, turnstile_required, error }`（触发人机验证时展示「去网页登录 ↗」按钮）；
    - `Profile`（邮箱、工作区、套餐、近 30 天用量/省钱、体验包进度条、打开控制台/升级/刷新/退出）。
  - `ClientStatus { client, title, detail, profile_path, action_kind }`：复制路径、确认手动导入、确认手动恢复、危险操作二次确认。

### 4.2 主题与系统 CJK 字体（`src/ui/theme.rs`）
- 完整复刻 Korvexor Portal 浅色系（对应原 `ui/styles.css`）：
  - 画布 `#f8fafc`、卡片 `#ffffff`、次级底 `#f1f5f9`、边框 `#e2e8f0`；
  - 主色 `#0e7490`（悬停 `#155e75`、柔青底 `#ecfeff`、柔青边 `#a5f3fc`）；
  - 正文 `#0f172a`、次文 `#64748b`；
  - 状态色：成功 `#ecfdf5 / #047857`、警告 `#fffbeb / #b45309`、错误 `#fef2f2 / #b91c1c`、关闭悬停 `#dc2626`。
- 字体加载：保留 `egui` 内置拉丁字体，按系统优先级读取系统自带 CJK 字体文件字节并追加到 `FontFamily::Proportional` 尾部（读取失败时优雅回退不崩溃）：
  - Windows：`C:\Windows\Fonts\msyh.ttc` → `msyhbd.ttc` → `simhei.ttf` → `simsun.ttc`；
  - macOS：`/System/Library/Fonts/PingFang.ttc` → `/System/Library/Fonts/Hiragino Sans GB.ttc` → `/System/Library/Fonts/STHeiti Light.ttc`。

### 4.3 视图层（`src/ui/view.rs`）
- 窗口：`760×560`，`with_resizable(false)`、`with_decorations(false)`、`with_icon(...)`（解码内嵌 `assets/gateway-logo.png`，原 `ui/assets/gateway-logo.png` 迁至 `icons/gateway-logo.png`）。
- 顶栏高度 `56px`：Logo + `Korvexor Gateway`（拖拽区）+ 右侧操作组（账号胶囊、控制台 ↗、官网 ↗、版本号/更新按钮、最小化/关闭按钮）。
- 中间主区：5 态引导条 + 2 张客户端卡片（横向或纵向紧凑排布，确保在 `760×560` 内无需滚动条即可完整展示）。
- 底部状态栏：隔离开发模式徽标、全局消息、更新状态/进度文本。
- 弹窗：通过半透明全屏遮罩 `egui::Area` + 居中 `egui::Window` 实现模态交互，支持 `Esc` 关闭和 `Enter` 提交表单。

---

## 5. 纯 Rust 在线更新设计（`src/desktop/updater.rs`）

### 5.1 编译期渠道配置（`build.rs`）
- 优先级：
  1. 环境变量 `KORVEXOR_UPDATE_ENDPOINT` + `KORVEXOR_UPDATE_PUBKEY`；
  2. 兼容旧发布脚本：解析环境变量 `TAURI_CONFIG` JSON 中的 `plugins.updater.endpoints[0]` 与 `plugins.updater.pubkey`（同时验证 `requireSignedVersion != false`）；
  3. 均未设置时编译为空配置，运行时返回 `state = "unavailable"`，提示「此版本或安装方式暂未启用在线更新」。
- 在 `build.rs` 声明 `println!("cargo:rerun-if-env-changed=...")`，并将配置写入 `OUT_DIR/update_channel.rs`。

### 5.2 检查、下载与验签流程
1. **检查更新（`check_update`）**：
   - 使用 `reqwest::blocking::Client`（`https_only(true)`、`no_proxy()`、`redirect::Policy::none()`、`timeout(20s)`）请求渠道 `endpoint`；
   - `HTTP 204` → 无可用更新；
   - `HTTP 200` → 解析 `latest.json`（`version` + `platforms[platform_key]`，其中平台键与原契约完全一致：`windows-x86_64`、`darwin-aarch64`、`darwin-x86_64`）；
   - 使用 `semver::Version` 严格校验 `remote > current`（拒绝同版本或降级）；
   - 校验 `signature` 非空，且 `update_policy::artifact_matches(endpoint, download_url, version, platform)` 通过（同源 HTTPS + 固定文件名格式）。
2. **断点续传下载（`download_resumable`）**：
   - 复用 `update_policy::validate_update_response`、`MAX_UPDATE_BYTES = 256MB`、`MAX_UPDATE_DURATION = 600s`、最多 6 次连续退避重试、最多 2 次从零重置、`Range` + `If-Range(ETag)`、可随时通过 `AtomicBool` 取消；
   - 通过回调持续发送 `(downloaded, total)` 给 UI 渲染实时百分比进度。
3. **Minisign 验签（`verify_signature`）**：
   - 使用 `minisign-verify` 对完整下载字节与 base64 解码后的 `signature` 进行校验；
   - 解析并核对签名的 trusted comment 中的版本号（兼容 Tauri signer 写入的 `version:<ver>` / `file:...` 格式，强制 `trusted_comment` 包含精确匹配的版本声明，防止版本替换攻击）。
4. **平台安装**：
   - **Windows**：将校验通过的 MSI 原子写入 `%LOCALAPPDATA%\com.korvexor.gateway-desktop\updates\korvexor-gateway-desktop-{ver}.msi`，执行日志轮转（保留最新 10 份 `logs/install/update-*.log`），启动 `msiexec /i <msi> /passive REBOOT=ReallySuppress /L*V! <log>`，随后通知主窗口关闭退出；
   - **macOS**：校验当前运行于 `/Applications/Korvexor Gateway.app` 或 `~/Applications/Korvexor Gateway.app`，用 `flate2` + `tar` 解压 `.app.tar.gz` 到同级临时目录，拒绝路径穿越/非法符号链接，读取 `Info.plist` 校验 `CFBundleIdentifier == com.korvexor.gateway-desktop` 与 `CFBundleShortVersionString == target_version`，原子替换旧 `.app`（保留 `.backup` 失败自动回滚），调用 `open -n <app_path>` 拉起新版本并退出当前进程。

---

## 6. 打包、发布与清理改造

### 6.1 Windows MSI（去 WebView2）
- **`build.rs`**：在 Windows 目标且 `feature = "desktop"` 下使用 `winresource` 嵌入 `icons/gateway-logo.ico`、产品名 `Korvexor Gateway` 与 `CARGO_PKG_VERSION`。
- **`packaging/windows/gateway-desktop.wxs`**：
  - 删除 `WEBVIEW2_MACHINE`、`WebView2Bootstrapper`、`InstallWebView2` 相关元素；
  - 保留 `UpgradeCode`、`HKLM\Software\Korvexor\GatewayDesktop\Installer`、`GatewayDataActions.CA.dll`（含历史 `EBWebView` 清理，兼容旧版迁移卸载）与快捷方式。
- **`scripts/build-windows-msi.ps1`**：
  - 版本号改为从 `cargo metadata --locked --no-deps --format-version 1` 读取（不再读取 `tauri.conf.json`）；
  - 删除下载和校验 `MicrosoftEdgeWebview2Setup.exe` 的步骤及 `-dWebView2Bootstrapper` 参数。
- **`scripts/test-windows-msi.ps1`**：
  - 移除 `WEBVIEW2_USER_DATA_FOLDER` 与 `tests/windows-webview-smoke.mjs` 调用；
  - 改为验证 MSI 不含 WebView2 引导器、安装注册表正确、主程序可执行 `--credential invalid` 返回退出码 `2` 且沙箱副本可正常启动并在超时前保持存活。

### 6.2 macOS `.app` / `.dmg` / `.app.tar.gz`（去 `@tauri-apps/cli`）
- **新增 `scripts/build-macos-bundle.sh`**：
  - 输入目标架构（`aarch64-apple-darwin` / `x86_64-apple-darwin`），执行 `cargo build --locked --release --features live --target "$TARGET"`；
  - 从 `Cargo.toml` 读取版本号，生成标准 `Korvexor Gateway.app`（`Contents/Info.plist`：`CFBundleIdentifier = com.korvexor.gateway-desktop`、`CFBundleExecutable = korvexor-gateway-desktop`、`CFBundleShortVersionString = $VERSION`、`LSMinimumSystemVersion = 14.0`、`CFBundleIconFile = gateway-logo.icns`、`NSHighResolutionCapable = true`）；
  - 复制二进制与 `icons/gateway-logo.icns`，执行 `codesign --force --deep --sign "${APPLE_SIGNING_IDENTITY:--}"`；
  - 用 `hdiutil create` 生成 `korvexor-gateway-desktop-$VERSION-macos-$ARCH.dmg`，并用 `tar -czf` 生成 `korvexor-gateway-desktop-$VERSION-macos-$ARCH.app.tar.gz`（供在线更新渠道签名使用）。
- **更新 `.github/workflows/macos-packages.yml` 与 `.github/workflows/release-preview.yml`**：
  - 移除 Node.js / `@tauri-apps/cli` 与 `node --test tests/ui.mjs ...`；
  - 统一执行 `cargo test --locked --features live --all-targets` + `scripts/build-macos-bundle.sh`，保留现有 `hdiutil` / `PlistBuddy` / `lipo` / `codesign` / `--credential invalid` 校验步骤。
- **更新 `scripts/desktop-preview-release.py`**：版本号从 `Cargo.toml` 读取，不再依赖 `tauri.conf.json`。

### 6.3 删除清单
- 目录：`ui/`（先将 `ui/assets/gateway-logo.png` 移至 `icons/gateway-logo.png`）、`capabilities/`
- 文件：`tauri.conf.json`、`tests/ui.mjs`、`tests/key-state-ui.mjs`、`tests/windows-webview-smoke.mjs`、`tests/windows-package.mjs`（其 MSI 契约校验迁入 `scripts/test-windows-msi.ps1` / Rust 测试）
- 文档同步更新：`README.md`、`docs/desktop-updates.md`（去除 Tauri/WebView2 描述，更新纯 Rust 构建与更新签名说明）。

---

## 7. 测试与验收计划

1. **核心业务 + 无头 UI 状态机单测**：
   - `cargo test --locked --all-targets`
   - `cargo test --locked --features desktop --all-targets`
   - `cargo test --locked --features live --all-targets`
   - 重点新增单测：
     - `ui::model`：5 态引导条全部转换、Codex/Claude 按钮状态矩阵、3 弹窗表单校验（邮箱/密码/验证码/Key）、下载与更新进度条状态、关闭拦截行为；
     - `desktop::updater`：manifest 解析、SemVer 降级拒收、minisign 合法验签 / 字节篡改拒收 / trusted comment 版本不匹配拒收 / 错误公钥拒收、Range 断点续传与取消；
     - `desktop::paths`：Windows / macOS 目录拼接与现有 `com.korvexor.gateway-desktop` 路径严格一致。
2. **本机 Windows 实测**：
   - `cargo run --locked --features desktop` 沙箱模式人工/视觉启动验证（无边框拖拽、中文字体清晰度、5 态引导条、2 卡片、3 弹窗切换、关闭按钮）；
   - `./scripts/build-windows-msi.ps1 -LocalBuild` 生成无 WebView2 的本地 MSI；
   - 核验 `korvexor-gateway-desktop.exe --credential invalid` 返回退出码 `2`、MSI 无 WebView2 依赖。
3. **macOS CI 验证**：
   - 推送分支后触发 `.github/workflows/macos-packages.yml` 验证 arm64 + x86_64 原生构建、DMG 挂载、`PlistBuddy`、`codesign` 与 `--credential` 校验全部通过。
