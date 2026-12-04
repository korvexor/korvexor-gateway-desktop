# Korvexor Gateway 桌面工具

用于配置 ChatGPT 桌面版中的 Codex 和 Claude Desktop。使用 Rust 和 Tauri 2，默认连接 `https://api.korvexor.cn`。

## 下载

已发布的 0.1.5 预览版提供 Windows MSI 与两种架构的 macOS DMG。[完整安装包及 SHA-256](https://github.com/korvexor/korvexor-gateway-desktop/releases/tag/v0.1.5)

### 历史安装包

[Windows x64 0.1.3 MSI 安装包](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.3/korvexor-gateway-desktop-0.1.3-windows-x64.msi) · [SHA-256](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.3/korvexor-gateway-desktop-0.1.3-windows-x64.msi.sha256)

[macOS 0.1.3 Apple Silicon DMG](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.3/korvexor-gateway-desktop-0.1.3-macos-arm64.dmg) · [SHA-256](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.3/korvexor-gateway-desktop-0.1.3-macos-arm64.dmg.sha256)

[macOS 0.1.3 Intel DMG](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.3/korvexor-gateway-desktop-0.1.3-macos-x86_64.dmg) · [SHA-256](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.3/korvexor-gateway-desktop-0.1.3-macos-x86_64.dmg.sha256)

[0.1.3 版本说明](https://github.com/korvexor/korvexor-gateway-desktop/releases/tag/v0.1.3) · [Windows x64 0.1.1 回退版本](https://github.com/korvexor/korvexor-gateway-desktop/releases/tag/v0.1.1)

[Windows x64 0.1.0 ZIP 解压版](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.0/korvexor-gateway-desktop-0.1.0-windows-x64-zip.zip) · [ZIP SHA-256](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.0/korvexor-gateway-desktop-0.1.0-windows-x64-zip.zip.sha256)

Windows 安装包为未签名预览版。macOS 安装包使用临时签名，Apple 公证尚未完成。

## macOS 使用方式

基础版要求 macOS 14 或更新版本。打开对应架构的 DMG，将 `Korvexor Gateway.app` 拖入「应用程序」，再从「应用程序」启动。

- Codex 支持应用 Gateway 配置、正常重启和恢复原配置。Codex Desktop 和 CLI 可读取同一份用户配置。
- Claude Desktop 通过官方 3P 配置导入。点击「准备导入」生成配置，去 Claude Desktop 导入并重启。清理前先在 Claude Desktop 切回原配置或官方登录方式。
- Gateway API Key 保存于系统钥匙串。请在独立测试账号或测试机上联调实际客户端。

## Windows 安装向导提示文件写入失败

如果 0.1.0 安装向导提示写入失败，请退出向导后安装上方的 MSI，再打开新建的「Korvexor Gateway Desktop」快捷方式。MSI 安装到当前用户目录 `%LOCALAPPDATA%\Programs\Korvexor Gateway`，由 Windows Installer 管理安装失败回滚。系统缺少 Microsoft Edge WebView2 Runtime 时，安装包会尝试通过微软的引导程序安装运行时。

0.1.0 ZIP 若仍需使用，请把压缩包内的 `Korvexor Gateway` 文件夹解压到 `%LOCALAPPDATA%`，然后双击文件夹里的程序。

## Windows 测试

在独立测试机或隔离 Windows 用户下安装官方客户端。Codex 使用 ChatGPT 官方 MSIX，Claude 使用官方安装包提供的 Claude MSIX。已只读核对的包标识为 `OpenAI.Codex_2p2nqsd0c76g0` 和 `Claude_pzs8sxrjxfjjc`。Claude 一键配置使用 Anthropic 文档支持的用户策略，要求 Claude Desktop 4.16336.0 或更新版本，且机器和用户未配置其他 Claude 策略。

1. 使用 MSI 将 Gateway 工具安装到当前用户默认目录 `%LOCALAPPDATA%\Programs\Korvexor Gateway` 并打开。标题下方显示「隔离开发模式」时，此次运行只会模拟。
2. 选择客户端，点击「配置网关」，输入 Gateway API Key 后使用「保存并重启」。若客户端没有正常退出，保存工作后可使用「重启应用」。配置要求该 Key 可使用 Gateway 的自动路由。
3. 在客户端开启一条新会话，确认流式响应与一次本地工具调用。从 Gateway 调用记录核对协议、模型和请求标识。
4. 回到工具点击「恢复配置」。确认重开后改回原 provider 或 Claude 原有模式。若用户在工具应用后改动了同一配置项，工具会显示冲突。

Codex 桌面版和 CLI 可读取同一份用户配置。设计首版覆盖桌面体验。Claude 使用当前 Windows 用户的官方 3P 策略，恢复时删除本工具写入且仍匹配的策略值。

## 本地开发

```sh
cargo test --locked --all-targets
node --test tests/ui.mjs
cargo run --locked --features desktop
```

默认开发版使用临时目录、模拟 Gateway 模型目录和模拟客户端重启。即使编译带 `live` 特性的二进制，Windows 仍需安装到上面的默认目录，macOS 需从实际应用包启动。

### 本地数据

Codex 和 Claude Desktop 的 Gateway API Key 各自保存在 Windows 凭据管理器或 macOS 钥匙串。客户端状态、验证结果和恢复所需的元数据按客户端保存为加锁并原子写入的本地文件。现有文件结构能覆盖这几项固定状态，无需引入 SQLite。

## 客户端验证包

需要 Rust 和 Tauri 系统依赖。在 Windows x64 上使用 PowerShell、包含 SDK 的 WiX Toolset 3.14 和 .NET Framework 4.x 编译器构建 MSI，验证脚本另需 Node.js。脚本默认查找 Tauri 的 WiX 工具缓存，也可用 `-WixDirectory` 提供 `candle.exe` 所在目录。

```powershell
./scripts/build-windows-msi.ps1
$version = (Get-Content -Raw tauri.conf.json | ConvertFrom-Json).version
./scripts/test-windows-msi.ps1 -Msi "./target/windows-msi/korvexor-gateway-desktop-$version-windows-x64.msi"
```

新构建的 MSI 提供安装和维护向导。需要在卸载时清理本地数据，可从开始菜单打开「Uninstall Korvexor Gateway Desktop」，再勾选「Delete Gateway Desktop local data」。清理选项默认关闭。若恢复尚未完成，请先在客户端卡片点击「恢复配置」。

在 macOS 上构建验证应用包。

```sh
APPLE_SIGNING_IDENTITY=- npx --yes --package @tauri-apps/cli@2.13.0 tauri build --features live --bundles app,dmg --ci -- --locked
```

macOS 版本使用系统钥匙串。Codex 走配置和重启。Claude 当前走官方 3P 导入，生成的 JSON 只有凭据助手引用。清理前先通过 Claude Desktop 切回原配置。macOS 构建、签名、公证和客户端端到端验收需要 macOS 环境。

## Gateway 桌面工具在线更新

工具启动后会检查更新。发现新版本时，官网链接和版本号旁会出现「更新」。点击版本号可以手动复查。在线更新需要使用启用签名渠道的安装包。发布步骤及 Windows 和 macOS 验收方式见 [在线更新文档](docs/desktop-updates.md)。

## Gateway 下载入口

在客户端卡片中使用「配置网关」或「修改配置」。已经保存 Key 时，可留空继续使用原 Key。工具配置 `korvexor/auto`，由 Gateway 自动选择模型。「连接测试」发送一条简短的测试消息。重启和恢复操作可直接在卡片中使用。

「下载 Codex」和「下载 Claude」使用各客户端已保存的 Key 申请下载，经由 [独立下载服务](installer-download/README.md) 获取安装包。下载完成后，同一按钮可打开系统安装，再检查安装结果。可用性取决于 Gateway 的下载授权和已上线的厂商目录，卡片提供「官方下载」入口。

- [ChatGPT 桌面版下载](https://chatgpt.com/download/)
- [Claude Desktop 下载](https://claude.com/download)
- [Claude Desktop 3P 部署方式](https://claude.com/docs/third-party/claude-desktop/configuration-format)
- [Gateway 桌面工具设计](docs/superpowers/specs/2026-12-02-gateway-desktop-design.md)
