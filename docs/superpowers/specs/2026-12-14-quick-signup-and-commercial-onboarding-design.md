# Gateway 桌面工具快捷邮箱注册、商业化快速上手与官网品牌视觉统一设计

**日期：** 2026-12-14  
**仓库：** `korvexor-gateway-desktop`  
**关联后端设计：** `korvexor-gateway/docs/superpowers/specs/2026-12-14-platform-trial-pool-and-desktop-summary-design.md`  
**视觉基准：** `korvexor-portal/src/styles/global.css`

---

## 1. 目标与范围

将 Korvexor Gateway 桌面工具从「仅支持手动粘贴 API Key 的配置器」升级为 **1 分钟冷启动商业转化入口**：
1. 在桌面端内置**快捷邮箱注册（邮箱 + 密码 + 6 位邮箱验证码）与登录**，直连权威认证中心 `https://accounts.korvexor.cn`；
2. 登录/注册后自动通过 `https://api.korvexor.cn/v1/key-actions` 签发专属 Gateway API Key（仅在 Rust 内存流转并存入系统钥匙串/凭据管理器），实现 Codex / Claude Desktop **零复制粘贴一键配置**与**安装包中继下载**；
3. 配合 Gateway 商业推广切入点（"免费领 10 万体验 Token，1 分钟接通 AI Coding，AST 省钱可见"），新增紧凑账号与上手引导条，展示体验包余量、30 天省钱效果及控制台/升级快捷入口；
4. 统一界面配色至 Korvexor 官网品牌色系（Light Slate + Cyan `#0e7490`）。

### 明确边界（不做）
- 不强迫登录：保留完整「手动输入 Gateway API Key」配置流程，兼容企业分发 Key 与已有老用户。
- 不绕过任何人机验证：若 Accounts 登录因多次输错要求 Cloudflare Turnstile，直接提示并提供「去网页登录 ↗」按钮。
- 不在桌面端内置支付弹窗或直接保存用户密码；升级与绑定自有模型商通过外部浏览器跳转受控 `https://console.korvexor.cn/...` 链接完成。
- 不破坏现有客户端配置/恢复事务及下载/自更新稳定性机制。

---

## 2. 官网统一品牌视觉规范（配色对齐 `korvexor-portal`）

全面替换当前深翠绿主题，精确复用 `korvexor-portal/src/styles/global.css` 令牌：

| 语义用途 | 色值 | 对应官网令牌 |
| --- | --- | --- |
| 窗口与主画布底色 | `#f8fafc` | `--color-surface` |
| 卡片与弹窗底色 | `#ffffff` | 卡片白底（配 `1px solid #e2e8f0` 边框与轻阴影 `0 1px 2px rgb(15 23 42 / 0.05)`） |
| 次级底色 / 次按钮 / 标签底 | `#f1f5f9` | `--color-surface-2` |
| 主文字 | `#0f172a` | `--color-ink` |
| 辅助文字 / 版本号 / 掩码 | `#64748b` | `--color-muted` |
| 品牌主色 / 主按钮 | `#0e7490`（hover `#155e75`，文字 `#ffffff`） | `--color-accent` |
| 品牌浅青底色（引导条 / `Auto` 标签） | `#ecfeff`（边框 `#a5f3fc`，文字 `#155e75`） | `--color-accent-soft` |
| 细分隔线与边框 | `#e2e8f0`（输入框聚焦边框 `#0e7490`） | `--color-border` |
| 成功 / 已连接徽章 | `#ecfdf5` 底 / `#047857` 字 / `#a7f3d0` 边 | Emerald |
| 提醒 / 体验额度耗尽 | `#fffbeb` 底 / `#b45309` 字 / `#fde68a` 边 | Amber |
| 错误 / 关闭按钮 hover | `#fef2f2` 底 / `#b91c1c` 字 / 关闭 hover `#dc2626` | Red |

- 字体栈保持纯系统字体（`"PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`），零外链资源，严格遵守现有 `csp: "default-src 'self'; ..."`。
- 窗口尺寸在 [tauri.conf.json](../../../tauri.conf.json) 微调为 **`width: 760, height: 560, minHeight: 560`**，保证顶部账号引导条 + 两张客户端卡片 + 底部状态栏无滚动条、视觉呼吸感充足。

---

## 3. 界面结构与商业化上手流程

### 3.1 顶栏（`60px`）
左侧：`Logo + Korvexor Gateway`  
右侧操作组：`[账号按钮（未登录："登录 / 注册"；已登录：邮箱缩略，点击打开账号面板）]` `[控制台 ↗]` `[官网 ↗]` `[版本号（点击检查更新）]` `[更新]` | `[最小化][关闭]`

### 3.2 紧凑账号与上手引导条（`52px`，位于两张客户端卡片上方）

根据登录态、客户端配置态与 `GET /v1/desktop/summary` 响应自动呈现 5 种状态：

1. **未登录 & 均未配置（冷启动强钩子）**：
   - 品牌浅青底色（`#ecfeff`），文案：`邮箱注册即领 10 万免费体验 Token · 1 分钟接通 Codex / Claude`
   - 操作：主按钮 **「免费邮箱注册」** + 次按钮 **「登录」**
2. **已登录 & 平台体验包可用（`mode == "trial"` 且 `!exhausted`）**：
   - 文案：`Free 体验包 · 剩余 {remaining} / {total} Token`（`requests > 0 && savedTokens > 0` 时追加 `· AST 已省 {savedPct}%`）
   - 操作：若有已安装未配置客户端，主按钮 **「一键配置」**；次按钮 **「控制台 ↗」**、**「升级」**
3. **已登录 & 体验包耗尽或需配置（`exhausted || mode == "setup_required"`）**：
   - 琥珀提醒底色（`#fffbeb`），文案：`体验额度已用完（或工作区未启用模型）· 绑定自有 Key 免费续用，或升级套餐`
   - 操作：主按钮 **「升级 / 绑自有 Key ↗」** + 次按钮 **「刷新」**
4. **已登录 & BYOK / 付费就绪（`mode == "byok"` 或非 `free` 套餐）**：
   - 文案：`{Tier} · {tenantName}` +（有 30 天数据时）`近 30 天 {requests} 次调用 · AST 已省 {savedTokens} Token`
   - 操作：**「控制台 ↗」** + **「刷新」**
5. **未登录 & 已有客户端配置（存量手动 Key 老用户）**：
   - 极简灰底（`#f1f5f9`），文案：`已使用本地 API Key 运行 · 登录 Korvexor 账号可查看用量与省钱统计`
   - 操作：轻量按钮 **「登录 / 注册」**

### 3.3 快捷邮箱注册与登录弹窗（`<dialog id="account-dialog">`）

- **Tab 1：邮箱快速注册（默认）**
  1. 输入邮箱 + 设置密码（≥ 8 位，明示密码要求）→ 点击「发送验证码并注册」→ `POST https://accounts.korvexor.cn/v1/auth/register/personal`。
  2. 常见分支处理：
     - 邮箱已注册 → 清晰提示「该邮箱已注册，请直接登录」并提供一键切至登录 Tab（保留已填邮箱）。
     - 返回 `emailVerificationRequired: true` → 自动切换至 **6 位验证码输入态**（展示目标邮箱、6 位数字输入框、服务端 `retryAfterSeconds` / 默认 60s 倒计时重发按钮 `POST /v1/auth/email-verify/request`）。
     - 提交 6 位码 → `POST https://accounts.korvexor.cn/v1/auth/email-verify/confirm` → 写入会话 Token → 拉取 `/v1/desktop/summary` → 关闭弹窗并高亮引导「一键配置」。
- **Tab 2：邮箱登录**
  - 输入邮箱 + 密码 → `POST https://accounts.korvexor.cn/v1/auth/login`。
  - 若服务端因连续输错要求 Turnstile（错误码/响应识别）→ 明确提示「当前需要安全人机验证，请在浏览器完成登录」+ 按钮 **「去网页登录 ↗」**（打开 `https://accounts.korvexor.cn`）。
- **已登录账号管理弹窗（点击顶栏邮箱）**：
  - 展示邮箱、工作区、套餐、体验包余量与 30 天省钱数据、快捷按钮「打开控制台 ↗」「升级 / 绑自有 Key ↗」「刷新状态」「退出登录」。

### 3.4 与「配置网关」弹窗及客户端下载的联动

- **填 Key 弹窗（`#key-editor`）**：底部新增轻量快捷条：
  - 未登录：`没有 API Key？` + 按钮 **「邮箱快速注册并自动获取」**
  - 已登录：`可直接` + 按钮 **「用当前账号自动生成 Key」**（跳过手动粘贴，直接自动签发 Key 并配置重启）
  - 手动输入 Key 的输入框与提交按钮完整保留。
- **一键配置（`account_auto_apply`）**：
  - 针对指定客户端（或「一键配置」按顺序配置所有已安装但未配置的客户端）：调用 `POST https://api.korvexor.cn/v1/key-actions`（`{ action: "CREATE", label: "Korvexor Desktop (Codex|Claude)", purpose: "BUSINESS" }`），拿到明文 `secret` 后**仅在 Rust 内存传递**，直接走既有 `Desktop::apply(client, &secret)` 写入系统凭据库、更新客户端配置并重启。
- **中继下载安装包联动**：
  - 若用户已登录但尚未配置任何客户端（例如刚装好桌面端、电脑上还没装 Codex/Claude），点击「下载 Codex / 下载 Claude」时若本地暂无 Key，可先自动签发一把桌面 Key 供中继下载鉴权并缓存到系统凭据库，实现「注册 → 下载客户端 → 安装 → 一键配置」全流程零手动抄 Key。

---

## 4. Rust 架构与安全设计

### 4.1 模块划分

| 模块文件 | 职责 | 依赖与测试性 |
| --- | --- | --- |
| `src/account.rs` | 账号与摘要 DTO（`AccountSession`, `AccountSummary`, `RegisterOutcome`）、邮箱/密码/6位验证码本地校验、Accounts 与 Gateway JSON 响应解析、统一脱敏中文错误映射、白名单外链校验 | 纯 Rust，零网络，全平台可单测 |
| `src/account/live.rs` | 生产异步 HTTP 客户端（`reqwest`，`https_only(true)`、`no_proxy()`、`redirect(Policy::none())`、超时 15s、响应体上限 64 KiB），封装 `/v1/auth/*`、`/v1/desktop/summary`、`/v1/key-actions` | 仅 `live && (windows \|\| macos) && !debug_assertions` 编译 |
| `src/desktop/account_commands.rs` | Tauri IPC 命令：`account_summary`、`account_register`、`account_verify_email`、`account_resend_code`、`account_login`、`account_logout`、`account_auto_apply`、`open_account_link`；受 `AppActivity` 互斥锁保护，含 401 时自动 `refresh` 一次 | Live 走 `account::live` + `credentials`；Sandbox 走内置内存模拟 |
| `src/desktop/credentials.rs` | 在 `KeySlot` 或独立 `AccountTokenSlot` 扩展 `AccountAccess`（`account-access`）与 `AccountRefresh`（`account-refresh`）槽位，复用 `com.korvexor.gateway-desktop` 系统凭据库 | Windows Credential Manager / macOS Keychain |
| `packaging/windows/gateway-data-actions.cs` | 卸载向导勾选清理数据时，同步删除 `account-access` 与 `account-refresh` 凭据 | 与现有客户端凭据清理一致 |

### 4.2 安全与错误处理约束

- **零明文落盘与零日志泄露**：密码仅用于当次 HTTPS POST 请求体，绝不保存；`accessToken`、`refreshToken` 与自动签发的 API Key 仅存系统凭据库并在 Rust 内存流转，不返回给前端 DOM，不写文件、不打日志。
- **外链主机白名单**：桌面端允许打开的商业跳转 URL 严格限制为 `https://www.korvexor.com`、`https://console.korvexor.cn`、`https://accounts.korvexor.cn`（防止服务端异常响应诱导跳转任意域名）。
- **退出账号隔离**：`account_logout` 仅删除 `account-access` / `account-refresh` 凭据并重置 UI 账号条，**绝不删除** Codex / Claude 已保存的 Gateway API Key。
- **老版本 Gateway 兼容降级**：若 `/v1/desktop/summary` 返回 `404`（例如后端尚未发布该接口），桌面端优雅降级为「已登录（基础模式）」：仍支持自动创建 Key 与一键配置，仅隐藏体验包余量与省钱统计，不报错阻断。
- **Token 过期自动续期**：调用 Gateway 接口遇 `401` 时，自动使用 `account-refresh` 调 `POST https://accounts.korvexor.cn/v1/auth/refresh` 换新一次并更新系统凭据库；若刷新仍失败，清除失效 Token 并提示重新登录。

---

## 5. 测试验证计划

1. **Rust 单元测试（`src/account.rs`）**：
   - 邮箱/密码/6位验证码格式校验；
   - Accounts 注册（需验证 / 邮箱已存在 / 限流 429）、OTP 校验、登录（成功 / 密码错误 / 触发 Turnstile 降级）、Refresh 响应解析；
   - Gateway `/v1/desktop/summary` 解析（`trial` / `exhausted` / `byok` / `setup_required` / 404 兼容降级）与 `key-actions` 响应解析；
   - 外链白名单拒绝非 Korvexor 域名与非 HTTPS 链接。
2. **Rust 沙箱集成测试（`tests/desktop.rs` 或 `tests/account.rs`）**：
   - 模拟注册 → 6 位验证 → 摘要读取 → 自动签发 Key 并一键应用到 Codex → 退出账号后 Codex 配置与 Key 仍完好。
3. **Node UI 回归测试（`tests/ui.mjs`、`tests/key-state-ui.mjs`）**：
   - 5 种账号引导条状态渲染与按钮行为；
   - 注册 → 验证码倒计时重发 → 完成登录 → 一键配置完整 DOM 交互；
   - Turnstile 降级提示与「去网页登录」动作；
   - 手动填 Key 路径与已有 21 项 UI/打包测试全部保持通过。
4. **Windows 打包测试（`tests/windows-package.mjs`）**：
   - 校验 `gateway-data-actions.cs` 包含 `account-access` 与 `account-refresh` 清理逻辑。
