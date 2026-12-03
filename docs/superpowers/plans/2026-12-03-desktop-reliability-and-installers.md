# 桌面配置可靠性、Key 管理与客户端安装

## 实施范围

- 修复配置、恢复与重启的状态回读、跨进程串行和异常恢复。对 Codex、Windows Claude 的自动路径做操作阶段回读。macOS Claude 使用厂商导入流程。
- 每个客户端显示凭据掩码、配置阶段、验证结论和验证时间。验证与更新通过系统凭据库，UI 仅接收脱敏状态。更新 Key 保留客户端原配置。
- 安装采用 Gateway 下载授权、独立下载服务和厂商签名校验。生产部署及真实代理节点联调单独验收。

## 接口约定

桌面使用 Gateway Key 请求 `POST /v1/desktop/download-authorizations`。JSON 有三个字段 `product`、`platform`、`arch`，值分别为 `codex|claude`、`windows|macos`、`x64|arm64`。

Gateway 将同样的字段和不含密钥的限额主体 `subject` 转给独立下载服务的 `POST /internal/v1/download-authorizations`，使用仅服务端可读的内部 Bearer 凭据。

下载服务返回 `downloadUrl`、`downloadToken`、`filename`、`sha256`、`sizeBytes`、`installerType`、`signer`、`version`。DMG 另须提供 `bundleId`。摘要为 64 位十六进制 SHA-256。签名标识在 Windows 为厂商当前签名证书的 SHA-256 指纹，在 macOS 为 Apple 开发者团队 ID。类型取 `msix|msixbundle|msi|exe|dmg|pkg`。Gateway 使用现有 `ApiResponse` 封装结果。下载 URL 对应固定资产，客户端仅用安装票据读文件。

独立下载服务负责官方资产目录、短期票据、断点请求与流量预算及服务端代理。目录、代理密码和内部凭据不得下发到桌面。生产缺失配置时关闭相应入口。

## 验证

1. 桌面隔离测试覆盖写入后读回失败、退出超时、重启待办、配置冲突、Key 更新失败保留原值以及导入状态。安装阶段校验尺寸、摘要及签名，同一文件通过后才能安装。
2. 下载服务在回环环境验证匿名、错资产、预期之外的路由、过期票据、限额、Range、完整性及错误恢复。使用测试代理和厂商数据样本代替实际节点。
3. Gateway 单测验证现有租户鉴权、输入窄化、专用授权调用和返回封装。原工作树未提交内容保留，Gateway 开发在单独工作树进行。
