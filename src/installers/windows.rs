use super::InstallerGrant;
use crate::process_output::bounded_output;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const VERIFY: &str = r#"
$ErrorActionPreference = 'Stop'
$signature = Get-AuthenticodeSignature -LiteralPath $env:KORVEXOR_INSTALLER_FILE
if ($signature.Status -ne 'Valid' -or $null -eq $signature.SignerCertificate) { exit 1 }
$hash = [Security.Cryptography.SHA256]::Create()
$actual = ([BitConverter]::ToString($hash.ComputeHash($signature.SignerCertificate.RawData))).Replace('-', '')
if ($actual -ne $env:KORVEXOR_INSTALLER_SIGNER) { exit 1 }
"#;

pub(super) fn verify(path: &Path, grant: &InstallerGrant) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").ok_or("无法找到 Windows 系统目录")?;
    let shell = PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = Command::new(shell);
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", VERIFY])
        .env("KORVEXOR_INSTALLER_FILE", path)
        .env("KORVEXOR_INSTALLER_SIGNER", &grant.signer)
        .creation_flags(0x0800_0000);
    let result = bounded_output(&mut command, Duration::from_secs(45));
    if !result.is_ok_and(|output| output.status.success()) {
        return Err("Windows 安装包签名或发布者指纹不匹配".into());
    }
    Ok(())
}

pub(super) fn launch(path: &Path, _grant: &InstallerGrant) -> Result<(), String> {
    open::that_detached(path).map_err(|_| "系统未能打开已校验的安装包".into())
}
