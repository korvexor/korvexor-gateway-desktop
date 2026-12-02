# Korvexor Gateway 桌面工具

用于配置 ChatGPT 桌面版中的 Codex 和 Claude Desktop。使用 Rust 和 Tauri 2，默认连接 `https://api.korvexor.cn`。

## 下载

[Windows x64 0.1.0 安装包](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.0/korvexor-gateway-desktop-0.1.0-windows-x64-setup.exe) · [SHA-256](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.0/korvexor-gateway-desktop-0.1.0-windows-x64-setup.exe.sha256) · [版本说明](https://github.com/korvexor/korvexor-gateway-desktop/releases/tag/v0.1.0)

[Windows x64 0.1.0 ZIP 解压版](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.0/korvexor-gateway-desktop-0.1.0-windows-x64-zip.zip) · [ZIP SHA-256](https://github.com/korvexor/korvexor-gateway-desktop/releases/download/v0.1.0/korvexor-gateway-desktop-0.1.0-windows-x64-zip.zip.sha256)

0.1.0 是用于 Windows 实机联调的未签名验证版。macOS 安装包待构建与验收。

### Windows 安装向导提示文件写入失败

选择 Abort 退出安装向导。关闭已打开的 Korvexor Gateway。按 `Win + R` 并输入 `%LOCALAPPDATA%`，然后将 ZIP 中的 `Korvexor Gateway` 文件夹复制到这个目录。双击其中的 `korvexor-gateway-desktop.exe` 启动。

ZIP 解压版使用系统的 Microsoft Edge WebView2 Runtime。保留上述启动路径，工具才能配置实际客户端。

## Windows 测试

在独立测试机或隔离 Windows 用户下安装官方客户端。Codex 使用 ChatGPT 官方 MSIX，Claude 使用官方安装包提供的 Claude MSIX。已只读核对的包标识为 `OpenAI.Codex_2p2nqsd0c76g0` 和 `Claude_pzs8sxrjxfjjc`。Claude 一键配置使用 Anthropic 文档支持的用户策略，要求 Claude Desktop 4.16336.0 或更新版本，且机器和用户未配置其他 Claude 策略。

1. 将 Gateway 工具安装到当前用户默认目录 `%LOCALAPPDATA%\Korvexor Gateway` 并打开。标题下方显示「隔离开发模式」时，此次运行只会模拟。
2. 填写可用 Gateway API Key，选择一个客户端，点击「配置并重启」。若提示客户端仍在运行，正常退出后使用「重启」。Codex 验证要求 Key 能访问工具支持的 Codex 模型。
3. 在客户端开启一条新会话，确认流式响应与一次本地工具调用。从 Gateway 调用记录核对协议、模型和请求标识。
4. 回到工具点击「恢复原配置」。确认重开后改回原 provider 或 Claude 原有模式。若用户在工具应用后改动了同一配置项，工具会显示冲突。

Codex 桌面版和 CLI 可读取同一份用户配置。设计首版覆盖桌面体验。Claude 使用当前 Windows 用户的官方 3P 策略，恢复时删除本工具写入且仍匹配的策略值。

## 本地开发

```sh
cargo test --locked --all-targets
node --test tests/ui.mjs
cargo run --locked --features desktop
```

默认开发版使用临时目录、模拟 Gateway 模型目录和模拟客户端重启。即使编译带 `live` 特性的二进制，Windows 仍需安装到上面的默认目录，macOS 需从实际应用包启动。

## 客户端验证包

需要 Rust、Tauri 系统依赖和 Node.js。构建命令选用对应 OS 的主机。

```sh
# Windows x64 验证安装包
npx --yes --package @tauri-apps/cli@2 tauri build --features live --bundles nsis --ci

# macOS 验证应用包
npx --yes --package @tauri-apps/cli@2 tauri build --features live --bundles app --ci
```

macOS 版本使用系统钥匙串。Codex 走配置和重启。Claude 当前走官方 3P 导入，生成的 JSON 只有凭据助手引用。清理前先通过 Claude Desktop 切回原配置。macOS 构建、签名、公证和客户端端到端验收需要 macOS 环境。

## Gateway 下载入口

工具内的「官方下载」打开厂商入口。Gateway 控制台统一下载页、安装包托管与按需的服务端兼容性调整，需要单独决策。

- [ChatGPT 桌面版下载](https://chatgpt.com/download/)
- [Claude Desktop 下载](https://claude.com/download)
- [Claude Desktop 3P 部署方式](https://claude.com/docs/third-party/claude-desktop/configuration-format)
- [Gateway 桌面工具设计](docs/superpowers/specs/2026-12-02-gateway-desktop-design.md)
