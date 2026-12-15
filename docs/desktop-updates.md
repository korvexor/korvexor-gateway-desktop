# Gateway 桌面工具在线更新

带有更新渠道配置的 Windows x64 MSI 版和 macOS 应用可在工具内检查和安装新版本。Windows 将更新交给计算机范围的 MSI 安装流程，安装完成后从快捷方式重新打开。macOS 替换应用包后重新启动。已安装但尚未启用渠道的版本需先手动安装启用渠道的版本。

更新配置随应用编译。默认构建的地址和公钥为空，工具显示「此版本或安装方式暂未启用在线更新」。Windows ZIP 和隔离开发模式也显示此状态。上线前需要授权的 HTTPS 入口、外部产物接收端、发布签名密钥和两个平台的验收记录。

## 打包和签名

在受控发布机上通过编译期环境变量注入纯 Rust 更新渠道配置：

- `KORVEXOR_UPDATE_ENDPOINT`：更新清单的 HTTPS 地址，例如 `https://api.korvexor.cn/v1/desktop-updates/latest.json`（预发布验证使用独立入口）。
- `KORVEXOR_UPDATE_PUBKEY`：minisign 公钥内容（兼容原始 minisign 公钥及 Tauri 编码的公钥文本）。

为兼容已有发布流水线，`build.rs` 同时保留对 `TAURI_CONFIG` JSON 环境变量的回退解析（当 `KORVEXOR_UPDATE_ENDPOINT` 和 `KORVEXOR_UPDATE_PUBKEY` 均未设置时，读取其中的 `/plugins/updater/endpoints` 与 `/plugins/updater/pubkey`）：

```json
{
  "plugins": {
    "updater": {
      "pubkey": "填入发布公钥文件内容",
      "endpoints": ["https://api.korvexor.cn/v1/desktop-updates/latest.json"],
      "requireSignedVersion": true
    }
  }
}
```

版本号统一由 `Cargo.toml`（并与 `Cargo.lock` 保持一致）中的三段数字版本号确定。使用机构保管的 minisign 签名私钥对更新包签名，并在受信任注释中写入 `version:<版本号>`（兼容标准 minisign 与 Tauri updater `.sig` 格式）。保留密钥备份及访问审计，发布流水线输出只记录源代码 SHA、文件 SHA-256 和验收状态。

### Windows x64

以现有 WiX 脚本打包。计算机范围的 MSI 升级保留原安装路径。使用 0.1.6 或更早的当前用户版时，先恢复已配置的客户端，再卸载旧版并手动安装新版。向构建进程注入 `KORVEXOR_UPDATE_ENDPOINT` 和 `KORVEXOR_UPDATE_PUBKEY` 后构建 MSI。对最终字节生成 minisign 更新签名（`.sig`），若使用 Authenticode，先完成 Authenticode 签名并验签。

```powershell
$version = ((cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json).packages | Where-Object { $_.name -eq 'korvexor-gateway-desktop' }).version
$env:KORVEXOR_UPDATE_ENDPOINT = 'https://api.korvexor.cn/v1/desktop-updates/latest.json'
$env:KORVEXOR_UPDATE_PUBKEY = Get-Content -Raw C:/release-config/gateway-updater.pub
./scripts/build-windows-msi.ps1
Remove-Item Env:KORVEXOR_UPDATE_ENDPOINT, Env:KORVEXOR_UPDATE_PUBKEY
$msi = "target/windows-msi/korvexor-gateway-desktop-$version-windows-x64.msi"
minisign -S -s C:/release-config/gateway-updater.key -t "timestamp:$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())`tfile:$(Split-Path -Leaf $msi)`tversion:$version" -m $msi -x "$msi.sig"
if ($LASTEXITCODE -ne 0) { throw '更新签名失败' }
$digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $msi).Hash.ToLowerInvariant()
Set-Content -LiteralPath "$msi.sha256" -Value "$digest  $(Split-Path -Leaf $msi)" -Encoding ascii
```

保留原始 `.msi` 和 `.msi.sig`，文件路径按实际 Cargo 输出目录取值。

### macOS Apple Silicon 和 Intel

在有发布签名和公证凭据的 macOS 构建机上，注入 `KORVEXOR_UPDATE_ENDPOINT` 和 `KORVEXOR_UPDATE_PUBKEY` 后，使用 `scripts/build-macos-bundle.sh` 分别构建两个架构。脚本会构建发布版二进制、组装并签名 `Korvexor Gateway.app`，同时产出首次安装用的 `.dmg` 与应用内更新用的 `.app.tar.gz`。分别对两个架构的应用包完成平台签名、公证和启动验证，再对 `.app.tar.gz` 生成包含 `version:<版本号>` 受信任注释的 minisign `.sig` 文件。

```sh
export KORVEXOR_UPDATE_ENDPOINT="https://api.korvexor.cn/v1/desktop-updates/latest.json"
export KORVEXOR_UPDATE_PUBKEY="$(cat /secure/release-config/gateway-updater.pub)"
version="$(cargo metadata --locked --no-deps --format-version 1 | python3 -c 'import json, sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"] == "korvexor-gateway-desktop"))')"
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  rustup target add "$target" || exit 1
  bash scripts/build-macos-bundle.sh --target "$target" || exit 1
  arch=$([ "$target" = "aarch64-apple-darwin" ] && echo arm64 || echo x86_64)
  archive="target/$target/release/bundle/macos/korvexor-gateway-desktop-${version}-macos-${arch}.app.tar.gz"
  minisign -S -s /secure/release-config/gateway-updater.key \
    -t "$(printf 'timestamp:%s\tfile:%s\tversion:%s' "$(date +%s)" "$(basename "$archive")" "$version")" \
    -m "$archive" -x "${archive}.sig" || exit 1
done
```

首次安装交付 DMG，在线渠道交付同一次构建生成的 `.app.tar.gz` 及配套 `.sig`，并计算各文件的 SHA-256。现有 GitHub Actions 工作流仅校验 DMG 构建、更新归档产出及包结构。

## HTTPS 入口与产物

Gateway 的 Nginx HTTPS 入口提供静态清单和版本化文件。客户端直连编译时配置的地址，从同源下载安装包。下载支持 HTTP Range 和 ETag，桌面工具请求无需 Gateway API Key。Ops 发布脚本从经批准的外部接收目录读入文件，核对摘要和更新签名，再切换清单。

| 请求 | 响应 |
| --- | --- |
| `GET /v1/desktop-updates/latest.json` | 稳定版 JSON 更新清单（兼容 Tauri updater / minisign 签名格式）。渠道尚无发布时返回 `204`。 |
| `GET /v1/desktop-updates/artifacts/{版本}/{文件名}` | 固定版本的 MSI、DMG、应用归档或对应的 `.sha256`。文件地址固定且不可覆盖。 |

以下示例以 `1.2.3` 表示待发布版本。`signature` 逐项填写对应 minisign `.sig` 文件的完整内容（支持原始 minisign 文本或 base64 编码的 Tauri 兼容签名），`url` 使用与清单一致的 HTTPS 源站。

```json
{
  "version": "1.2.3",
  "platforms": {
    "windows-x86_64": {
      "signature": "填写 Windows MSI 的 .sig 内容",
      "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/1.2.3/korvexor-gateway-desktop-1.2.3-windows-x64.msi"
    },
    "darwin-aarch64": {
      "signature": "填写 Apple Silicon 归档的 .sig 内容",
      "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/1.2.3/korvexor-gateway-desktop-1.2.3-macos-arm64.app.tar.gz"
    },
    "darwin-x86_64": {
      "signature": "填写 Intel 归档的 .sig 内容",
      "url": "https://api.korvexor.cn/v1/desktop-updates/artifacts/1.2.3/korvexor-gateway-desktop-1.2.3-macos-x86_64.app.tar.gz"
    }
  }
}
```

每个版本都提供完整的 Windows x64 MSI、Apple Silicon DMG 和 Intel DMG，供首次安装和手动更新。Windows 复用同一份 MSI 作为应用内更新包，两种 macOS 架构另各提供一份 `.app.tar.gz`。

先把五个文件连同校验材料传入已授权的外部接收端。五个文件均需附 `.sha256`，MSI 和两份归档还需附 `.sig`。若打包后重命名归档或 DMG，请按最终文件名重新生成摘要。发布脚本校验后原子切换清单。逐一从公网回读并核对摘要，再公开 GitHub Release，附上同一版本的 MSI、两份 DMG 和校验文件的外部链接。桌面工具内置更新器下载更新后会使用 minisign 验证签名，并确认受信任注释中的版本与清单吻合。

## 上线验收

在隔离的 Windows 测试账户和两种架构的真实 macOS 环境，先用完整安装包装好启用验收渠道的较低版本。使用现有的客户端配置和 Key，完成应用内检查、下载、更新和再次打开，核对当前版本、原有配置和系统凭据。测试更新下载中断与重试、重复点击、篡改安装包、错误签名、签名与版本不符、发布较旧版本及更新服务不可用。另验证 Windows 已经交给系统的厂商安装流程完成前，工具会等该安装状态结束后才接受自身更新。
