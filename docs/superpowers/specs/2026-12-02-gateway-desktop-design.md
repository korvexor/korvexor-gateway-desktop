# Korvexor Gateway 桌面工具首版设计

## 发布范围

首版支持 macOS 上的 ChatGPT 桌面版 Codex 和 Claude Desktop。Windows 在能够复用配置、恢复、凭据和界面逻辑，且仅需补齐系统凭据、进程启停、安装包及对应验收时同期发布。若 Windows 独有的客户端行为需要单独维护配置流程，或包安装与端到端验证影响 macOS 发布，先交付 macOS，再安排 Windows。CLI、OpenCode 和 Linux 在后续版本适配。

用户已提供 Windows 测试条件，先在 Windows 交付功能验证包并收集运行证据。macOS 的正式发布优先设定仍用于发布排期。

使用独立 Git 仓库 `korvexor/korvexor-gateway-desktop`，安装包通过 GitHub Releases 分发。桌面外壳采用 Tauri 2，界面使用随安装包交付的静态页面。配置解析、凭据、网络请求、恢复和进程管理由 Rust 实现。

## 用户流程

1. 工具显示两个客户端的安装和配置状态。未安装时提供厂商的官方下载入口。
2. 用户输入一把 Gateway API Key，选择客户端并点击「配置并重启」。工具默认使用 `https://api.korvexor.cn`，按客户端生成正确的协议地址。配置后可继续用同一把 Key 配置另一客户端。
3. 工具检查客户端版本和现有配置，查询 Gateway 模型目录以验证 Key 和模型权限。配置结果与重启结果分别显示。首次验收以官方客户端实际发出并完成一条流式请求为准。
4. 配置前记录会受影响的设置。应用成功后发起正常退出，等待目标实例退出，再通过系统入口启动同一个客户端。遇到活动任务、退出失败或目标不明确时提示用户处理当前会话，并预留「立即重启」重试入口。Codex 当前位于 ChatGPT 桌面版内，关闭时可能也影响该应用中的其他任务。
5. 「恢复原配置」还原首次切换前本工具管理的字段或选定的配置档案。其余设置与会话保留。若用户或客户端已经手动更改了同一字段，先显示冲突，保留外部修改，等待用户选择。恢复后按相同步骤重启。

## 协议与客户端配置

### Codex 桌面版

用户配置添加 Korvexor 自定义 provider，连接 Gateway `/v1`，使用 Responses 协议。Rust 以保留格式的 TOML 编辑方式合并受管字段，保留注释和无关设置。现有同名第三方 provider 由工具识别为冲突。Codex 桌面版与 CLI 可读同一份用户配置，发布说明需注明实际影响。

认证使用 Codex 官方支持的 `model_providers.<id>.auth` 命令读取系统凭据库。首版先验证客户端能识别且 Gateway 实际按约定路由的模型 ID。若使用 `auto` 等网关别名，需用经过验证的本地 Codex 目录描述该别名，并校验模型实际支持的能力。现有通用 `/v1/models` 用于 Gateway 权限预检。

### Claude Desktop

使用官方 Claude Desktop 3P 配置，地址为 Gateway 根 URL，Bearer 鉴权，与现有 Anthropic Messages、模型列表和计数端点联调。使用官方支持的 `inferenceCredentialHelper` 从系统凭据库取 Key，原有配置档案按名称保留。模型目录若需要额外的协议提示头，优先验证现有 Gateway 支持的 `X-Korvexor-Protocol: anthropic`。同时验证客户端能识别返回的 Claude 模型，以及实际流式输出和一次工具调用。

在隔离 macOS 机器上先通过官方导入建立基准，再验证指定版本的用户本地配置档案切换、重启和恢复。只为通过全流程验证的版本开放一键操作。未知版本或无法安全识别本地配置时，提供官方导入指引和不含明文 Key 的配置文件，由 Claude Desktop 应用配置并重启。检测到锁定推理配置的组织策略时，显示策略状态。Windows 同期发布时需要独立验证上述流程，包括其实际安装形式与配置优先级。

Windows 验证包使用 Anthropic 文档中的当前用户策略，记录工具负责的策略值。机器级策略或已有其他用户策略存在时显示冲突。恢复时按记录比较并移除匹配的值，以便重新启用先前的 Claude 配置。

## 密钥与配置变更

- macOS 使用钥匙串，Windows 使用凭据管理器。客户端通过绝对路径调用安装包内的 Rust 凭据助手入口。密钥只用于受控的凭据交付和对 Gateway 的鉴权请求。配置文件、备份、日志、临时导出和命令参数不含本工具录入的明文 Key。两款客户端可以录入同一把 Key，凭据按客户端独立存放。
- 每个客户端串行执行配置和恢复。修改前读取并校验配置，记录字段原值和拟写入值，提交前再次检查源配置。单个文件通过同目录原子替换提交，多文件或凭据变更记录可恢复的事务状态。写入失败时恢复已完成的变更。重启失败时保留已写入的有效配置，并允许重试启动或恢复原配置。
- 本地开发版通过编译配置只能访问工具创建的临时目录、模拟凭据库和模拟进程。开发版路径检查拒绝指向目录之外的链接和重解析点。开发验收使用回环网关模拟请求。真实客户端接入、重启和恢复只在独立系统账号或一次性测试机上验证，避免写入开发机的智能体配置。

## 下载入口与 Gateway 决策

桌面工具内置两个官方 HTTPS 下载入口，按系统展示对应说明。新安装的 Codex 用户从 ChatGPT 桌面应用进入 Codex。Claude 用户通过 Anthropic 的 Claude Desktop 下载页选择安装包。

Gateway 控制台规划「客户端下载」入口，初始方案指向厂商站点，并说明桌面工具、API Key 和接入步骤。若需要由 Gateway 直接提供安装包，需另行决定镜像的分发权限、存储、版本更新、摘要校验和回退方式。控制台链接、安装包托管以及联调发现的服务端接口缺口均提交用户决策。当前独立项目以 Gateway 已有协议接口为实施依据。

## 验收与平台顺序

1. 在临时测试目录验收应用、重复应用、更新密钥、恢复、首次文件不存在、格式错误、用户修改冲突和写入中断恢复。核验初始文件、开发机用户配置和其他进程不会被测试写入或重启。
2. 在隔离 macOS 环境，分别验证两个官方客户端的安装识别、网关设置、流式对话、一次工具调用、正常重启和恢复。留存客户端版本、Gateway 请求关联标识和结果，不记录密钥或用户内容。
3. 验证 macOS 安装包在干净环境可安装、启动、调用凭据助手，并按目标发布渠道完成签名与公证。目标架构按两款官方客户端共同通过的范围发布。
4. 在同一核心上评估 Windows。首先验证官方客户端检测和退出重启，确认 Claude 3P 路径与凭据助手行为，完成安装包与上述端到端验收后再纳入同期发布。若发现额外的实质工作，记录对应差异，并按 macOS 优先顺序继续交付。

## 依据

- [Codex 接入网关及桌面版重启](https://learn.chatgpt.com/docs/enterprise/connect-to-a-gateway)
- [ChatGPT 桌面应用与 Codex](https://learn.chatgpt.com/docs/app)
- [Claude Desktop 3P 连接 LLM 网关](https://claude.com/docs/third-party/claude-desktop/gateway)
- [Claude Desktop 本地导入与重启](https://claude.com/docs/third-party/claude-desktop/in-app-configuration)
- [Claude Desktop 凭据助手](https://claude.com/docs/third-party/claude-desktop/credential-helper)
- [Tauri 应用分发](https://v2.tauri.app/distribute/)
- [Codex 官方下载入口](https://chatgpt.com/download/)
- [Claude Desktop 官方下载入口](https://claude.com/download)
