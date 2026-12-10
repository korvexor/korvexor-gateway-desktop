# Korvexor 桌面安装包下载服务

服务使用 Node.js 24 自带的 HTTP、TLS 和流模块。运行 `npm test` 可用本地模拟上游与代理验证授权和下载。运行 `npm start` 启动服务，默认在 `127.0.0.1:8080` 监听。也可以用 `node --env-file=.env src/main.js` 显式加载本地环境文件。测试目录中的证书和私钥只供回环环境测试。

生产 HTTPS 入口把 `GET /v1/installers/` 下的请求转发至这个进程。Gateway 在私有入口调用 `POST /internal/v1/download-authorizations`，内网路由也应保护传输凭据。对外入口仅暴露下载路由并保留请求的 `Authorization` 与 `Range`。入口日志需要忽略 `Authorization` 和响应正文，关闭 HTTP 调试跟踪及安装包响应的缓存和压缩。

## 配置

- `INSTALLER_PUBLIC_ORIGIN` 为桌面可访问的 HTTPS 源站地址，例如 `https://installers.example.com`。
- `INSTALLER_CATALOG_FILE` 指向审核后的目录 JSON。未填写时服务使用空目录，空目录的授权和下载入口返回 404。
- `INSTALLER_INTERNAL_BEARER_TOKEN` 为 Gateway 与下载服务共享的独立凭据。启用任何资产时必填，使用随机生成的至少 32 字符 Bearer 凭据，由服务端密钥配置注入。
- `INSTALLER_UPSTREAM_PROXY_ORIGIN` 为取包代理的源站地址，例如 `https://proxy.example.com:8443`。在服务从厂商取包的模式下，启用资产时必填。跨主机使用 HTTPS，同机 `127.0.0.1` 或 `[::1]` 的受控代理可使用 HTTP。代理需允许对已审核的厂商域名建立 HTTPS 隧道。
- `INSTALLER_UPSTREAM_PROXY_USERNAME` 和 `INSTALLER_UPSTREAM_PROXY_PASSWORD` 成对配置为代理的 Basic 认证凭据。安装包票据和 Gateway 凭据仅在服务的入站端使用，代理凭据仅发往配置的代理。
- 与现有阿里云 sing-box 同机时，可设置 `INSTALLER_UPSTREAM_PROXY_ORIGIN=socks5h://127.0.0.1:2080`，代理用户名和密码留空。此模式仅接受显式端口的回环地址，下载服务通过本机 sing-box 访问目录内的厂商地址。
- `INSTALLER_CACHE_ROOT` 为可选的、由服务账号独占的预建目录。默认使用系统临时目录。服务在其中创建专用缓存目录，正常停止时清理。异常终止后，可在确认进程退出后清理其遗留的缓存目录。
- `INSTALLER_APPROVED_ASSET_ROOT` 为可选的绝对目录。已核验的文件按 `<小写 SHA-256>.installer` 命名，部署时由发布账号管理并向下载进程提供只读访问。服务先校验文件长度和摘要再提供下载，缺失或不匹配时返回 502。此模式可以省略上游代理配置，客户请求只读取已核验的文件。
- `INSTALLER_LISTEN_HOST` 和 `INSTALLER_LISTEN_PORT` 可为私有入口调整绑定地址。每套入口运行一个进程，令牌、额度与缓存都由该进程管理。重启会使已签发的票据失效。

## 审核安装包

目录根节点中的 `origins` 按 `codex` 和 `claude` 分别列出已核实的厂商 HTTPS 源站地址。`assets` 中每条记录使用 `product`、`platform`、`arch` 唯一定位一个版本。记录包含以下字段。

- `sourceUrl` 为已审核的官方资产 URL。`redirectUrls` 中逐一列出允许跟进的完整 URL，最多四个。重定向目标同样需要属于该产品已审核的源站。
- `version` 填写安装后的厂商版本号。
- `filename`、`sizeBytes` 与 `sha256` 对应已核验的安装包文件、字节数和 SHA-256 摘要。
- `installerType` 在 Windows 支持 `msix`、`msixbundle`、`msi`、`exe`，以及 Codex 专用的 `zip`；在 macOS 使用 `dmg` 或 `pkg`。当前桌面交付适配 Windows Claude MSIX 和 Codex 离线 ZIP。
- `signer` 在 Windows 填写签名证书的 SHA-256 指纹，在 macOS 填写 Apple 开发者团队 ID。`dmg` 资产必须提供应用的 `bundleId`。

从厂商发布渠道确认 URL、完整文件、版本和签名，再填写目录。更新安装包时，审核新版本的全部元数据并重启进程加载目录。运行中每条资产的地址由产品、平台、架构及摘要确定。上游调整响应内容、超时或完整性不符时返回 502，可用有效票据按额度重试。

Codex Windows `zip` 只允许 `bundleId=OpenAI.Codex_2p2nqsd0c76g0`，采用 ZIP Stored，且恰好包含 `application.msix` 和 `license.xml` 两个文件。`signer` 对应内部原始 MSIX 的厂商签名证书，`sha256/sizeBytes` 对应完整 ZIP。必须启用 `INSTALLER_APPROVED_ASSET_ROOT`；该 ZIP 由审核环境组合官方原文件，`sourceUrl` 留存原 MSIX 官方来源，不将该来源作为 ZIP 的在线回退。桌面导出原始文件并添加内置的手动安装入口，不执行下载内容。

## 请求及限额

Gateway 使用内部 Bearer 凭据发送 JSON，字段为 `product`、`platform`、`arch` 和稳定的非密钥标识 `subject`。客户端使用响应中的 `downloadToken` 作为独立 Bearer 凭据请求 `downloadUrl`。下载地址为 `/v1/installers/{product}/{platform}/{arch}/{sha256}`，成功响应直接返回安装包。

首个下载请求将资产写入进程私有缓存，验证大小和 SHA-256 后才可提供任何文件内容。缓存命中可直接读文件和提供单段 `Range`，并使用基于摘要的强 ETag 处理 `If-Range`。票据签发与下载响应均使用 `Cache-Control: no-store`。

默认票据有效期为 5 分钟，每票据最多尝试 16 次下载，累计下载额度为资产大小的两倍。每个主体每小时最多签发 8 张票据和请求 3 GiB。下载开始发送文件时按所请求的字节数计入额度，包括中断的传输。单主体最多同时处理 2 个下载，全服务最多 16 个。单个资产上限 1 GiB，缓存目录上限 4 GiB，上游冷缓存最长 3 分钟，下行最长 60 分钟。已开始的传输可继续完成；续传时票据已到期，桌面重新申请票据，并确认摘要、长度、签名和版本完全一致后继续，避免混合不同版本。

按运行容量可使用 `INSTALLER_LIMITS` 传入 JSON 对象，支持 `ticketTtlMs`、`ticketRequests`、`subjectWindowMs`、`subjectTickets`、`subjectBytes`、`subjectLimit`、`activeGlobal`、`activeSubject`、`assetBytes`、`catalogBytes`、`upstreamTimeoutMs` 和 `transferTimeoutMs`。限额耗尽返回 429。入口的下载响应超时应覆盖上游与下行所需时间。
