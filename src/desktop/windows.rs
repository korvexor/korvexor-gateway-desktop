use super::Client;
use crate::process_output::bounded_output;
use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const WINDOWS_CLIENT_SCRIPT: &str = include_str!("windows.ps1");
const CREATE_NO_WINDOW: u32 = 0x08000000;
const ERROR_SUCCESS: i32 = 0;
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
const PACKAGE_INFORMATION_BASIC: u32 = 0x0000_0000;
const MIN_CLAUDE_VERSION: PackageVersion = (4, 16336, 0, 0);
const MISSING_CLIENT_ERROR: &str = "未找到支持的官方 MSIX 客户端";

type PackageVersion = (u16, u16, u16, u16);

#[repr(C)]
struct PackageId {
    reserved: u32,
    processor_architecture: u32,
    version: u64,
    name: *mut u16,
    publisher: *mut u16,
    resource_id: *mut u16,
    publisher_id: *mut u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetPackagesByPackageFamily(
        package_family_name: *const u16,
        count: *mut u32,
        package_full_names: *mut *mut u16,
        buffer_length: *mut u32,
        buffer: *mut u16,
    ) -> i32;
    fn PackageIdFromFullName(
        package_full_name: *const u16,
        flags: u32,
        buffer_length: *mut u32,
        buffer: *mut u8,
    ) -> i32;
    fn GetPackagePathByFullName(
        package_full_name: *const u16,
        path_length: *mut u32,
        path: *mut u16,
    ) -> i32;
}

fn known_families(client: Client) -> &'static [&'static str] {
    match client {
        Client::Codex => &[
            "OpenAI.Codex_2p2nqsd0c76g0",
            "OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0",
        ],
        Client::Claude => &["Claude_pzs8sxrjxfjjc"],
    }
}

fn wide_null(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(Some(0)).collect()
}

fn package_full_names(family: &str) -> Vec<Vec<u16>> {
    let family = wide_null(family);
    let mut count = 0u32;
    let mut buffer_length = 0u32;
    for _ in 0..3 {
        if count == 0 || buffer_length == 0 {
            let status = unsafe {
                GetPackagesByPackageFamily(
                    family.as_ptr(),
                    &mut count,
                    std::ptr::null_mut(),
                    &mut buffer_length,
                    std::ptr::null_mut(),
                )
            };
            if status != ERROR_INSUFFICIENT_BUFFER || count == 0 || buffer_length == 0 {
                return Vec::new();
            }
        }
        let mut pointers = vec![std::ptr::null_mut::<u16>(); count as usize];
        let mut buffer = vec![0u16; buffer_length as usize];
        let status = unsafe {
            GetPackagesByPackageFamily(
                family.as_ptr(),
                &mut count,
                pointers.as_mut_ptr(),
                &mut buffer_length,
                buffer.as_mut_ptr(),
            )
        };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if status != ERROR_SUCCESS {
            return Vec::new();
        }
        let base = buffer.as_ptr() as usize;
        let end = base + buffer.len() * size_of::<u16>();
        let mut names = Vec::with_capacity(count as usize);
        for &pointer in pointers.iter().take(count as usize) {
            let address = pointer as usize;
            if address < base || address >= end || (address - base) % size_of::<u16>() != 0 {
                continue;
            }
            let offset = (address - base) / size_of::<u16>();
            if let Some(len) = buffer[offset..].iter().position(|&unit| unit == 0)
                && len > 0
            {
                let mut full_name = Vec::with_capacity(len + 1);
                full_name.extend_from_slice(&buffer[offset..offset + len]);
                full_name.push(0);
                names.push(full_name);
            }
        }
        return names;
    }
    Vec::new()
}

fn package_version(full_name: &[u16]) -> Option<PackageVersion> {
    if full_name.last() != Some(&0) {
        return None;
    }
    let mut length = 0u32;
    let status = unsafe {
        PackageIdFromFullName(
            full_name.as_ptr(),
            PACKAGE_INFORMATION_BASIC,
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if status != ERROR_INSUFFICIENT_BUFFER || (length as usize) < size_of::<PackageId>() {
        return None;
    }
    let mut aligned = vec![0u64; (length as usize).div_ceil(size_of::<u64>())];
    let status = unsafe {
        PackageIdFromFullName(
            full_name.as_ptr(),
            PACKAGE_INFORMATION_BASIC,
            &mut length,
            aligned.as_mut_ptr() as *mut u8,
        )
    };
    if status != ERROR_SUCCESS || (length as usize) < size_of::<PackageId>() {
        return None;
    }
    let version = unsafe { (*(aligned.as_ptr() as *const PackageId)).version };
    Some((
        (version >> 48) as u16,
        (version >> 32) as u16,
        (version >> 16) as u16,
        version as u16,
    ))
}

fn package_has_install_path(full_name: &[u16]) -> bool {
    if full_name.last() != Some(&0) {
        return false;
    }
    let mut length = 0u32;
    let status =
        unsafe { GetPackagePathByFullName(full_name.as_ptr(), &mut length, std::ptr::null_mut()) };
    if status != ERROR_INSUFFICIENT_BUFFER || length <= 1 {
        return false;
    }
    let mut buffer = vec![0u16; length as usize];
    let status =
        unsafe { GetPackagePathByFullName(full_name.as_ptr(), &mut length, buffer.as_mut_ptr()) };
    status == ERROR_SUCCESS && length > 1 && buffer[0] != 0
}

fn select_version(client: Client, family_versions: &[Vec<PackageVersion>]) -> Result<String, String> {
    let Some(version) = family_versions
        .iter()
        .find_map(|versions| versions.iter().copied().max())
    else {
        return Err(MISSING_CLIENT_ERROR.into());
    };
    if matches!(client, Client::Claude) && version < MIN_CLAUDE_VERSION {
        return Err(MISSING_CLIENT_ERROR.into());
    }
    let (major, minor, build, revision) = version;
    Ok(format!("{major}.{minor}.{build}.{revision}"))
}

fn run_restart(client: Client) -> Result<(), String> {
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
        .env("KORVEXOR_DESKTOP_ACTION", "restart")
        .creation_flags(CREATE_NO_WINDOW);
    match bounded_output(&mut command, Duration::from_secs(50)) {
        Ok(output) if output.status.success() => return Ok(()),
        Ok(output) => {
            let error = String::from_utf8_lossy(&output.stderr);
            // Only fixed diagnostics may reach the UI, never arbitrary shell output or paths.
            if error.contains("Codex quit shortcut blocked: focus") {
                return Err(
                    "Windows 未允许激活 Codex 窗口。请解锁桌面，将 Codex 打开到前台后重试。".into(),
                );
            }
            if error.contains("Codex quit shortcut blocked: keys") {
                return Err("请松开键盘上的快捷键，再点击重启应用。".into());
            }
            if error.contains("Codex quit shortcut blocked: input") {
                return Err(
                    "Windows 阻止了退出命令。请将 Codex 与本工具以相同用户和权限运行，再重试。"
                        .into(),
                );
            }
            if error.contains("Codex quit shortcut blocked: dialog")
                || error.contains("Client is still running")
            {
                return Err(
                    "客户端尚未退出，请在客户端处理正在进行的任务或退出确认，再重试。".into(),
                );
            }
            if error.contains("New client window not detected") {
                return Err(
                    "客户端已退出，但未检测到新窗口。请重新点击重启应用，或从开始菜单打开客户端。"
                        .into(),
                );
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
            return Err("等待客户端重启超时，请检查客户端窗口或退出确认后重试。".into());
        }
        Err(_) => {}
    }
    Err(
        "无法确认客户端已重启。请保存工作，从客户端菜单或系统托盘选择「退出」，再点击「重启应用」。"
            .into(),
    )
}

pub(super) fn installed_version(_home: &Path, client: Client) -> Result<String, String> {
    let family_versions: Vec<Vec<PackageVersion>> = known_families(client)
        .iter()
        .map(|family| {
            package_full_names(family)
                .into_iter()
                .filter(|name| package_has_install_path(name))
                .filter_map(|name| package_version(&name))
                .collect()
        })
        .collect();
    select_version(client, &family_versions)
}

pub(super) fn reopen(_home: &Path, client: Client) -> Result<(), String> {
    run_restart(client)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_codex_and_claude_package_versions_natively() {
        assert_eq!(
            package_version(&wide_null(
                "OpenAI.Codex_26.1201.5006.0_x64__2p2nqsd0c76g0"
            )),
            Some((26, 1201, 5006, 0))
        );
        assert_eq!(
            package_version(&wide_null(
                "OpenAI.Codex_26.1201.41126.0_x64__2p2nqsd0c76g0"
            )),
            Some((26, 1201, 41126, 0))
        );
        assert_eq!(
            package_version(&wide_null("Claude_10.0.0.0_x64__pzs8sxrjxfjjc")),
            Some((10, 0, 0, 0))
        );
        assert_eq!(package_version(&wide_null("not-a-valid-full-name")), None);
    }

    #[test]
    fn selects_codex_family_by_priority_and_highest_version() {
        let preferred = select_version(
            Client::Codex,
            &[
                vec![(26, 1100, 9000, 0), (26, 1201, 5006, 0)],
                vec![(26, 1201, 41126, 0)],
            ],
        );
        assert_eq!(preferred.as_deref(), Ok("26.1201.5006.0"));

        let fallback = select_version(Client::Codex, &[vec![], vec![(1, 2026, 300, 0)]]);
        assert_eq!(fallback.as_deref(), Ok("1.2026.300.0"));

        assert_eq!(
            select_version(Client::Codex, &[vec![], vec![]]),
            Err(MISSING_CLIENT_ERROR.into())
        );
    }

    #[test]
    fn compares_claude_minimum_version_numerically() {
        assert_eq!(
            select_version(Client::Claude, &[vec![(4, 16335, 9, 9)]]),
            Err(MISSING_CLIENT_ERROR.into())
        );
        assert_eq!(
            select_version(Client::Claude, &[vec![(4, 16336, 0, 0)]]).as_deref(),
            Ok("4.16336.0.0")
        );
        assert_eq!(
            select_version(Client::Claude, &[vec![(10, 0, 0, 0)]]).as_deref(),
            Ok("10.0.0.0")
        );
    }

    #[test]
    fn missing_package_family_returns_empty_without_shelling_out() {
        assert!(package_full_names("Korvexor.Nonexistent_2p2nqsd0c76g0").is_empty());
    }
}
