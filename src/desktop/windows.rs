use super::Client;
use crate::process_output::bounded_output;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const WINDOWS_CLIENT_SCRIPT: &str = include_str!("windows.ps1");
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn run(client: Client, action: &str) -> Result<String, String> {
    let windows = std::env::var_os("SystemRoot").ok_or("无法定位 Windows 系统目录")?;
    let powershell = PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut command = Command::new(powershell);
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            WINDOWS_CLIENT_SCRIPT,
        ])
        .env("KORVEXOR_DESKTOP_CLIENT", client.id())
        .env("KORVEXOR_DESKTOP_ACTION", action)
        .creation_flags(CREATE_NO_WINDOW);
    let budget = if action == "detect" { 8 } else { 50 };
    if let Ok(output) = bounded_output(&mut command, Duration::from_secs(budget))
        && output.status.success()
    {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().into());
    }
    Err(if action == "detect" {
        "未找到支持的官方 MSIX 客户端"
    } else {
        "无法确认客户端已重启。请保存工作，从客户端菜单或系统托盘选择「退出」，再点击「重启应用」。"
    }
    .into())
}

pub(super) fn installed_version(_home: &Path, client: Client) -> Result<String, String> {
    run(client, "detect")
}

pub(super) fn reopen(_home: &Path, client: Client) -> Result<(), String> {
    run(client, "restart").map(|_| ())
}
