use super::Client;
use super::paths;
use crate::process_output::bounded_output;
use std::ffi::OsStr;
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const WINDOWS_CLIENT_SCRIPT: &str = include_str!("windows.ps1");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const ERROR_SUCCESS: i32 = 0;
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
const PACKAGE_INFORMATION_BASIC: u32 = 0x0000_0000;
const MIN_CLAUDE_VERSION: PackageVersion = (4, 16336, 0, 0);
const MISSING_CLIENT_ERROR: &str = "未找到支持的官方 MSIX 客户端";

type PackageVersion = (u16, u16, u16, u16);

pub(super) struct Detection {
    pub(super) version: String,
    pub(super) desktop_app_installed: bool,
}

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
        Client::ClaudeCode | Client::Cursor | Client::OpenCode => &[],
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
            if address < base
                || address >= end
                || !(address - base).is_multiple_of(size_of::<u16>())
            {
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

fn detect_msix_version(client: Client) -> Result<String, String> {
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

fn select_msix_family<'a>(
    client: Client,
    families: &'a [&'static str],
    family_versions: &[Vec<PackageVersion>],
) -> Option<&'a str> {
    families
        .iter()
        .zip(family_versions.iter())
        .find_map(|(&family, versions)| {
            let max_version = versions.iter().copied().max()?;
            if matches!(client, Client::Claude) && max_version < MIN_CLAUDE_VERSION {
                return None;
            }
            Some(family)
        })
}

fn find_installed_msix_family(client: Client) -> Option<&'static str> {
    let families = known_families(client);
    let family_versions: Vec<Vec<PackageVersion>> = families
        .iter()
        .map(|family| {
            package_full_names(family)
                .into_iter()
                .filter(|name| package_has_install_path(name))
                .filter_map(|name| package_version(&name))
                .collect()
        })
        .collect();
    select_msix_family(client, families, &family_versions)
}

fn msix_app_id(client: Client) -> Option<&'static str> {
    match client {
        Client::Claude => Some("Claude"),
        Client::Codex => Some("App"),
        Client::ClaudeCode | Client::Cursor | Client::OpenCode => None,
    }
}

fn msix_launch_arg(family: &str, client: Client) -> Option<String> {
    let app_id = msix_app_id(client)?;
    Some(format!("shell:AppsFolder\\{family}!{app_id}"))
}

fn launch_msix_app(client: Client) -> Result<(), String> {
    let family =
        find_installed_msix_family(client).ok_or_else(|| MISSING_CLIENT_ERROR.to_string())?;
    let target = msix_launch_arg(family, client)
        .ok_or_else(|| "不支持通过 MSIX 启动该客户端".to_string())?;
    let explorer = paths::system_windows_dir()?.join("explorer.exe");
    Command::new(explorer)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|_| "无法启动桌面客户端".to_string())
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn find_on_path(names: &[&str]) -> Option<PathBuf> {
    let path_env = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_env) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn extract_semver(raw: &str) -> Option<String> {
    for token in raw.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',') {
        let cleaned = token.trim_start_matches('v').trim();
        let mut parts = cleaned.split('.');
        if let (Some(maj), Some(min)) = (parts.next(), parts.next())
            && !maj.is_empty()
            && maj.chars().all(|c| c.is_ascii_digit())
            && !min.is_empty()
            && min.chars().all(|c| c.is_ascii_digit())
        {
            return Some(cleaned.to_owned());
        }
    }
    None
}

fn has_unsafe_cmd_metacharacters(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return true;
    };
    text.chars().any(|c| {
        matches!(
            c,
            '&' | '|' | '^' | '%' | '!' | '<' | '>' | ';' | '"' | '\r' | '\n'
        )
    })
}

fn read_npm_shim_package_version(executable: &Path, package_rel_paths: &[&str]) -> Option<String> {
    let dir = executable.parent()?;
    for rel in package_rel_paths {
        let candidate = dir.join("node_modules").join(rel).join("package.json");
        if let Some(version) = read_package_json_version(&candidate) {
            return Some(version);
        }
    }
    None
}

fn run_cli_version(executable: &Path, npm_package_rel_paths: &[&str]) -> Option<String> {
    let ext = executable
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "ps1" {
        // Never invoke `.ps1` scripts (especially with `-ExecutionPolicy Bypass`) during polling.
        return None;
    }
    if (ext == "cmd" || ext == "bat")
        && let Some(version) = read_npm_shim_package_version(executable, npm_package_rel_paths)
    {
        return Some(version);
    }
    let mut cmd = if ext == "cmd" || ext == "bat" {
        if has_unsafe_cmd_metacharacters(executable) {
            return None;
        }
        let cmd_exe = paths::system_windows_dir().ok()?.join(r"System32\cmd.exe");
        let mut c = Command::new(cmd_exe);
        c.args(["/D", "/C"]).arg(executable).arg("--version");
        c
    } else {
        let mut c = Command::new(executable);
        c.arg("--version");
        c
    };
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = bounded_output(&mut cmd, Duration::from_secs(4))
        .ok()
        .filter(|out| out.status.success())?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    extract_semver(&stdout).or_else(|| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        extract_semver(&stderr)
    })
}

fn read_package_json_version(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    json.get("version")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
}

fn find_bundled_codex_cli(local_app_data: &Path) -> Option<PathBuf> {
    let bin_root = local_app_data.join("OpenAI").join("Codex").join("bin");
    let entries = fs::read_dir(&bin_root).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join("codex.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_cursor_exe(home: &Path) -> Option<PathBuf> {
    let local = env_dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
    let program_files = env_dir("ProgramFiles").unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let candidates = [
        local.join("Programs").join("cursor").join("Cursor.exe"),
        program_files.join("Cursor").join("Cursor.exe"),
    ];
    for candidate in candidates {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    find_on_path(&["cursor.exe", "cursor.cmd"])
}

fn find_opencode_desktop_exe(home: &Path) -> Option<PathBuf> {
    let local = env_dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
    let candidates = [
        local
            .join("Programs")
            .join("@opencode-aidesktop")
            .join("OpenCode.exe"),
        local.join("Programs").join("OpenCode").join("OpenCode.exe"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

fn find_opencode_cli(home: &Path) -> Option<PathBuf> {
    if let Some(found) = find_on_path(&["opencode.exe", "opencode.cmd"]) {
        return Some(found);
    }
    let roaming = env_dir("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
    let candidates = [
        home.join(".opencode").join("bin").join("opencode.exe"),
        home.join(".bun").join("bin").join("opencode.exe"),
        home.join("scoop").join("shims").join("opencode.exe"),
        roaming.join("npm").join("opencode.cmd"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

fn find_codex_cli_in(
    local: &Path,
    roaming: &Path,
    path_candidate: Option<PathBuf>,
) -> Option<PathBuf> {
    path_candidate
        .or_else(|| find_bundled_codex_cli(local))
        .or_else(|| {
            let npm = roaming.join("npm").join("codex.cmd");
            npm.is_file().then_some(npm)
        })
}

fn find_codex_cli(home: &Path) -> Option<PathBuf> {
    let local = env_dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
    let roaming = env_dir("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
    find_codex_cli_in(&local, &roaming, find_on_path(&["codex.exe", "codex.cmd"]))
}

fn find_claude_code_cli_in(
    home: &Path,
    local: &Path,
    roaming: &Path,
    path_candidate: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(found) = path_candidate {
        return Some(found);
    }
    let candidates = [
        local
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join("claude.exe"),
        home.join(".local").join("bin").join("claude.exe"),
        roaming.join("npm").join("claude.cmd"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

fn find_claude_code_cli(home: &Path) -> Option<PathBuf> {
    let local = env_dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
    let roaming = env_dir("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
    find_claude_code_cli_in(
        home,
        &local,
        &roaming,
        find_on_path(&["claude.exe", "claude.cmd"]),
    )
}

fn find_windows_terminal_in(local: &Path, path_candidate: Option<PathBuf>) -> Option<PathBuf> {
    let app_alias = local
        .join("Microsoft")
        .join("WindowsApps")
        .join("wt.exe");
    if app_alias.is_file() {
        return Some(app_alias);
    }
    path_candidate
}

fn find_windows_terminal(home: &Path) -> Option<PathBuf> {
    let local = env_dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
    find_windows_terminal_in(&local, find_on_path(&["wt.exe"]))
}

#[derive(Debug, PartialEq, Eq)]
struct SpawnPlan {
    program: PathBuf,
    args: Vec<std::ffi::OsString>,
    current_dir: Option<PathBuf>,
    creation_flags: u32,
}

impl SpawnPlan {
    fn spawn(&self) -> std::io::Result<std::process::Child> {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        if let Some(dir) = &self.current_dir {
            command.current_dir(dir);
        }
        if self.creation_flags != 0 {
            command.creation_flags(self.creation_flags);
        }
        command.spawn()
    }
}

fn is_ps1(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ps1"))
}

fn is_cmd_or_bat(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

fn build_cli_terminal_launch_plan(
    executable: &Path,
    home: &Path,
    title: &str,
    wt_exe: Option<&Path>,
    cmd_exe: &Path,
) -> Result<SpawnPlan, String> {
    if is_ps1(executable) || has_unsafe_cmd_metacharacters(executable) {
        return Err("客户端可执行路径包含不支持的特殊字符，无法自动启动".into());
    }
    if let Some(wt) = wt_exe {
        return Ok(SpawnPlan {
            program: wt.to_path_buf(),
            args: vec![
                "-w".into(),
                "0".into(),
                "nt".into(),
                "--title".into(),
                title.into(),
                "-d".into(),
                home.as_os_str().to_os_string(),
                "--".into(),
                cmd_exe.as_os_str().to_os_string(),
                "/D".into(),
                "/K".into(),
                executable.as_os_str().to_os_string(),
            ],
            current_dir: None,
            creation_flags: 0,
        });
    }
    Ok(SpawnPlan {
        program: cmd_exe.to_path_buf(),
        args: vec![
            "/D".into(),
            "/K".into(),
            executable.as_os_str().to_os_string(),
        ],
        current_dir: Some(home.to_path_buf()),
        creation_flags: CREATE_NEW_CONSOLE,
    })
}

fn build_gui_or_cmd_launch_plan(executable: &Path, cmd_exe: &Path) -> Result<SpawnPlan, String> {
    if is_ps1(executable) {
        return Err("不支持直接执行 PowerShell 脚本启动客户端".into());
    }
    if is_cmd_or_bat(executable) {
        if has_unsafe_cmd_metacharacters(executable) {
            return Err("客户端可执行路径包含不支持的特殊字符，无法自动启动".into());
        }
        return Ok(SpawnPlan {
            program: cmd_exe.to_path_buf(),
            args: vec![
                "/D".into(),
                "/C".into(),
                executable.as_os_str().to_os_string(),
            ],
            current_dir: None,
            creation_flags: CREATE_NO_WINDOW,
        });
    }
    Ok(SpawnPlan {
        program: executable.to_path_buf(),
        args: Vec::new(),
        current_dir: None,
        creation_flags: 0,
    })
}

fn launch_cli_in_terminal(executable: &Path, home: &Path, title: &str) -> Result<(), String> {
    let cmd_exe = paths::system_windows_dir()?.join(r"System32\cmd.exe");
    if let Some(wt) = find_windows_terminal(home) {
        let wt_plan = build_cli_terminal_launch_plan(executable, home, title, Some(&wt), &cmd_exe)?;
        if wt_plan.spawn().is_ok() {
            return Ok(());
        }
    }
    let fallback_plan = build_cli_terminal_launch_plan(executable, home, title, None, &cmd_exe)?;
    fallback_plan
        .spawn()
        .map(|_| ())
        .map_err(|_| format!("无法在终端中启动 {title}"))
}

fn launch_gui_or_cmd(executable: &Path, error_message: &str) -> Result<(), String> {
    let cmd_exe = paths::system_windows_dir()?.join(r"System32\cmd.exe");
    let plan = build_gui_or_cmd_launch_plan(executable, &cmd_exe)?;
    plan.spawn()
        .map(|_| ())
        .map_err(|_| error_message.to_string())
}

#[derive(Debug, PartialEq, Eq)]
enum LaunchAction {
    Msix(&'static str),
    GuiOrCmd {
        executable: PathBuf,
        error_message: &'static str,
    },
    CliInTerminal {
        executable: PathBuf,
        title: &'static str,
    },
}

fn resolve_launch_action(
    client: Client,
    msix_family: Option<&'static str>,
    gui_exe: Option<PathBuf>,
    cli_exe: Option<PathBuf>,
) -> Result<LaunchAction, String> {
    match client {
        Client::Claude => msix_family
            .map(LaunchAction::Msix)
            .ok_or_else(|| MISSING_CLIENT_ERROR.to_string()),
        Client::Codex => {
            if let Some(family) = msix_family {
                return Ok(LaunchAction::Msix(family));
            }
            cli_exe
                .map(|executable| LaunchAction::CliInTerminal {
                    executable,
                    title: "Codex",
                })
                .ok_or_else(|| "未检测到 Codex 客户端或命令行工具".to_string())
        }
        Client::ClaudeCode => cli_exe
            .map(|executable| LaunchAction::CliInTerminal {
                executable,
                title: "Claude Code",
            })
            .ok_or_else(|| "未检测到 Claude Code CLI".to_string()),
        Client::Cursor => gui_exe
            .map(|executable| LaunchAction::GuiOrCmd {
                executable,
                error_message: "无法启动 Cursor IDE",
            })
            .ok_or_else(|| "未检测到 Cursor IDE".to_string()),
        Client::OpenCode => {
            if let Some(executable) = gui_exe {
                return Ok(LaunchAction::GuiOrCmd {
                    executable,
                    error_message: "无法启动 OpenCode 桌面端",
                });
            }
            cli_exe
                .map(|executable| LaunchAction::CliInTerminal {
                    executable,
                    title: "OpenCode",
                })
                .ok_or_else(|| "未检测到 OpenCode CLI 或桌面端".to_string())
        }
    }
}

fn run_restart(client: Client) -> Result<(), String> {
    let windows = paths::system_windows_dir()?;
    let powershell = windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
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

pub(super) fn detect(home: &Path, client: Client) -> Result<Detection, String> {
    match client {
        Client::Codex => {
            if let Ok(version) = detect_msix_version(Client::Codex) {
                return Ok(Detection {
                    version,
                    desktop_app_installed: true,
                });
            }
            if let Some(bin) = find_codex_cli(home) {
                let version =
                    run_cli_version(&bin, &["@openai/codex"]).unwrap_or_else(|| "CLI".into());
                return Ok(Detection {
                    version,
                    desktop_app_installed: false,
                });
            }
            Err(MISSING_CLIENT_ERROR.into())
        }
        Client::Claude => {
            let version = detect_msix_version(Client::Claude)?;
            Ok(Detection {
                version,
                desktop_app_installed: true,
            })
        }
        Client::ClaudeCode => {
            let bin = find_claude_code_cli(home).ok_or_else(|| "未检测到 Claude Code CLI".to_string())?;
            let version =
                run_cli_version(&bin, &["@anthropic-ai/claude-code"]).unwrap_or_else(|| "CLI".into());
            Ok(Detection {
                version,
                desktop_app_installed: false,
            })
        }
        Client::Cursor => {
            let exe = find_cursor_exe(home).ok_or_else(|| "未检测到 Cursor IDE".to_string())?;
            let pkg_version = exe
                .parent()
                .and_then(|dir| read_package_json_version(&dir.join("resources").join("app").join("package.json")));
            let version = pkg_version.unwrap_or_else(|| "Installed".into());
            Ok(Detection {
                version,
                desktop_app_installed: true,
            })
        }
        Client::OpenCode => {
            let cli = find_opencode_cli(home);
            let desktop = find_opencode_desktop_exe(home);
            if let Some(bin) = cli {
                let version = run_cli_version(&bin, &["opencode-ai", "opencode"])
                    .unwrap_or_else(|| "CLI".into());
                return Ok(Detection {
                    version,
                    desktop_app_installed: desktop.is_some(),
                });
            }
            if let Some(exe) = desktop {
                let pkg_version = exe
                    .parent()
                    .and_then(|dir| read_package_json_version(&dir.join("resources").join("app").join("package.json")));
                return Ok(Detection {
                    version: pkg_version.unwrap_or_else(|| "Desktop".into()),
                    desktop_app_installed: true,
                });
            }
            Err("未检测到 OpenCode CLI 或桌面端".into())
        }
    }
}

pub(super) fn reopen(_home: &Path, client: Client) -> Result<(), String> {
    if !client.supports_restart() {
        return Ok(());
    }
    run_restart(client)
}

pub(super) fn launch_client(home: &Path, client: Client) -> Result<(), String> {
    let action = match client {
        Client::Claude => resolve_launch_action(
            client,
            find_installed_msix_family(Client::Claude),
            None,
            None,
        )?,
        Client::Codex => {
            let family = find_installed_msix_family(Client::Codex);
            let cli = if family.is_none() {
                find_codex_cli(home)
            } else {
                None
            };
            resolve_launch_action(client, family, None, cli)?
        }
        Client::ClaudeCode => resolve_launch_action(client, None, None, find_claude_code_cli(home))?,
        Client::Cursor => resolve_launch_action(client, None, find_cursor_exe(home), None)?,
        Client::OpenCode => {
            let gui = find_opencode_desktop_exe(home);
            let cli = if gui.is_none() {
                find_opencode_cli(home)
            } else {
                None
            };
            resolve_launch_action(client, None, gui, cli)?
        }
    };
    match action {
        LaunchAction::Msix(_) => launch_msix_app(client),
        LaunchAction::GuiOrCmd {
            executable,
            error_message,
        } => launch_gui_or_cmd(&executable, error_message),
        LaunchAction::CliInTerminal { executable, title } => {
            launch_cli_in_terminal(&executable, home, title)
        }
    }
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

    #[test]
    fn semver_extractor_parses_cli_version_lines() {
        assert_eq!(extract_semver("codex-cli 0.179.0-alpha.5.1"), Some("0.179.0-alpha.5.1".into()));
        assert_eq!(extract_semver("2.1.354 (Claude Code)"), Some("2.1.354".into()));
        assert_eq!(extract_semver("v1.15.13"), Some("1.15.13".into()));
        assert_eq!(extract_semver("no version here"), None);
    }

    #[test]
    fn rejects_cmd_metacharacters_and_ps1_execution_and_reads_npm_package_json() {
        assert!(!has_unsafe_cmd_metacharacters(Path::new(
            r"C:\Users\Alice\AppData\Roaming\npm\codex.cmd"
        )));
        assert!(!has_unsafe_cmd_metacharacters(Path::new(
            r"C:\Program Files (x86)\Tool\codex.cmd"
        )));
        for bad in [
            r"C:\tmp\a&calc\codex.cmd",
            r"C:\tmp\a|calc\codex.cmd",
            r"C:\tmp\a^b\codex.cmd",
            r"C:\tmp\%TEMP%\codex.cmd",
            r"C:\tmp\a!b!\codex.cmd",
            r"C:\tmp\a<b\codex.cmd",
            r"C:\tmp\a>b\codex.cmd",
            r"C:\tmp\a;b\codex.cmd",
            "C:\\tmp\\a\nb\\codex.cmd",
        ] {
            assert!(
                has_unsafe_cmd_metacharacters(Path::new(bad)),
                "must reject unsafe cmd path: {bad}"
            );
        }

        let dir = tempfile::tempdir().unwrap();
        let ps1 = dir.path().join("opencode.ps1");
        fs::write(&ps1, "Write-Output '1.2.3'").unwrap();
        assert_eq!(run_cli_version(&ps1, &[]), None);

        let pkg_dir = dir
            .path()
            .join("node_modules")
            .join("@anthropic-ai")
            .join("claude-code");
        fs::create_dir_all(&pkg_dir).unwrap();
        fs::write(pkg_dir.join("package.json"), r#"{"version":"2.1.99"}"#).unwrap();
        let shim = dir.path().join("claude.cmd");
        fs::write(&shim, "@echo off\r\nexit /b 1\r\n").unwrap();
        assert_eq!(
            run_cli_version(&shim, &["@anthropic-ai/claude-code"]).as_deref(),
            Some("2.1.99")
        );
    }

    #[test]
    fn msix_launch_arg_maps_claude_and_codex_families() {
        assert_eq!(
            msix_launch_arg("Claude_pzs8sxrjxfjjc", Client::Claude).as_deref(),
            Some(r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude")
        );
        assert_eq!(
            msix_launch_arg("OpenAI.Codex_2p2nqsd0c76g0", Client::Codex).as_deref(),
            Some(r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App")
        );
        assert_eq!(msix_launch_arg("any", Client::ClaudeCode), None);
        assert_eq!(msix_launch_arg("any", Client::Cursor), None);
        assert_eq!(msix_launch_arg("any", Client::OpenCode), None);
    }

    #[test]
    fn select_msix_family_respects_priority_and_claude_min_version() {
        let codex_families = known_families(Client::Codex);
        assert_eq!(
            select_msix_family(
                Client::Codex,
                codex_families,
                &[vec![(26, 1218, 14179, 0)], vec![(26, 1218, 50000, 0)]],
            ),
            Some("OpenAI.Codex_2p2nqsd0c76g0")
        );
        assert_eq!(
            select_msix_family(
                Client::Codex,
                codex_families,
                &[vec![], vec![(1, 2026, 300, 0)]],
            ),
            Some("OpenAI.ChatGPT-Desktop_2p2nqsd0c76g0")
        );

        let claude_families = known_families(Client::Claude);
        assert_eq!(
            select_msix_family(Client::Claude, claude_families, &[vec![(4, 16335, 9, 9)]]),
            None
        );
        assert_eq!(
            select_msix_family(Client::Claude, claude_families, &[vec![(20, 3155, 2, 0)]]),
            Some("Claude_pzs8sxrjxfjjc")
        );
    }

    #[test]
    fn cli_terminal_launch_prefers_windows_terminal_and_falls_back_to_cmd() {
        let exe = Path::new(r"C:\Users\Alice\AppData\Roaming\npm\claude.cmd");
        let home = Path::new(r"C:\Users\Alice");
        let wt = Path::new(r"C:\Users\Alice\AppData\Local\Microsoft\WindowsApps\wt.exe");
        let cmd = Path::new(r"C:\Windows\System32\cmd.exe");

        let wt_plan = build_cli_terminal_launch_plan(exe, home, "Claude Code", Some(wt), cmd)
            .expect("wt plan");
        assert_eq!(wt_plan.program, wt);
        assert_eq!(wt_plan.creation_flags, 0);
        assert_eq!(
            wt_plan.args,
            vec![
                std::ffi::OsString::from("-w"),
                "0".into(),
                "nt".into(),
                "--title".into(),
                "Claude Code".into(),
                "-d".into(),
                home.as_os_str().to_os_string(),
                "--".into(),
                cmd.as_os_str().to_os_string(),
                "/D".into(),
                "/K".into(),
                exe.as_os_str().to_os_string(),
            ]
        );

        let cmd_plan =
            build_cli_terminal_launch_plan(exe, home, "Claude Code", None, cmd).expect("cmd plan");
        assert_eq!(cmd_plan.program, cmd);
        assert_eq!(cmd_plan.current_dir.as_deref(), Some(home));
        assert_eq!(cmd_plan.creation_flags, CREATE_NEW_CONSOLE);
        assert_eq!(
            cmd_plan.args,
            vec![
                std::ffi::OsString::from("/D"),
                "/K".into(),
                exe.as_os_str().to_os_string(),
            ]
        );

        assert!(
            build_cli_terminal_launch_plan(
                Path::new(r"C:\tmp\evil&calc\claude.cmd"),
                home,
                "Claude Code",
                Some(wt),
                cmd,
            )
            .is_err()
        );
        assert!(
            build_cli_terminal_launch_plan(
                Path::new(r"C:\tmp\claude.ps1"),
                home,
                "Claude Code",
                None,
                cmd,
            )
            .is_err()
        );
    }

    #[test]
    fn gui_or_cmd_launch_wraps_cmd_safely_and_spawns_exe_directly() {
        let cmd = Path::new(r"C:\Windows\System32\cmd.exe");
        let cursor_exe = Path::new(r"C:\Users\Alice\AppData\Local\Programs\cursor\Cursor.exe");
        let direct = build_gui_or_cmd_launch_plan(cursor_exe, cmd).unwrap();
        assert_eq!(direct.program, cursor_exe);
        assert!(direct.args.is_empty());
        assert_eq!(direct.creation_flags, 0);

        let cursor_cmd = Path::new(r"C:\Users\Alice\AppData\Local\Programs\cursor\bin\cursor.cmd");
        let wrapped = build_gui_or_cmd_launch_plan(cursor_cmd, cmd).unwrap();
        assert_eq!(wrapped.program, cmd);
        assert_eq!(wrapped.creation_flags, CREATE_NO_WINDOW);
        assert_eq!(
            wrapped.args,
            vec![
                std::ffi::OsString::from("/D"),
                "/C".into(),
                cursor_cmd.as_os_str().to_os_string(),
            ]
        );

        assert!(
            build_gui_or_cmd_launch_plan(Path::new(r"C:\tmp\a&b\cursor.cmd"), cmd).is_err()
        );
        assert!(build_gui_or_cmd_launch_plan(Path::new(r"C:\tmp\cursor.ps1"), cmd).is_err());
    }

    #[test]
    fn find_claude_code_cli_detects_winget_links_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let local = dir.path().join("local");
        let roaming = dir.path().join("roaming");
        let winget_exe = local
            .join("Microsoft")
            .join("WinGet")
            .join("Links")
            .join("claude.exe");
        fs::create_dir_all(winget_exe.parent().unwrap()).unwrap();
        fs::write(&winget_exe, b"").unwrap();

        assert_eq!(
            find_claude_code_cli_in(&home, &local, &roaming, None),
            Some(winget_exe)
        );
    }

    #[test]
    fn resolve_launch_action_dispatches_all_five_clients() {
        assert_eq!(
            resolve_launch_action(Client::Claude, Some("Claude_pzs8sxrjxfjjc"), None, None),
            Ok(LaunchAction::Msix("Claude_pzs8sxrjxfjjc"))
        );
        assert_eq!(
            resolve_launch_action(
                Client::Codex,
                Some("OpenAI.Codex_2p2nqsd0c76g0"),
                None,
                Some(PathBuf::from(r"C:\npm\codex.cmd")),
            ),
            Ok(LaunchAction::Msix("OpenAI.Codex_2p2nqsd0c76g0"))
        );
        assert_eq!(
            resolve_launch_action(
                Client::Codex,
                None,
                None,
                Some(PathBuf::from(r"C:\npm\codex.cmd")),
            ),
            Ok(LaunchAction::CliInTerminal {
                executable: PathBuf::from(r"C:\npm\codex.cmd"),
                title: "Codex",
            })
        );
        assert_eq!(
            resolve_launch_action(
                Client::ClaudeCode,
                None,
                None,
                Some(PathBuf::from(r"C:\WinGet\Links\claude.exe")),
            ),
            Ok(LaunchAction::CliInTerminal {
                executable: PathBuf::from(r"C:\WinGet\Links\claude.exe"),
                title: "Claude Code",
            })
        );
        assert_eq!(
            resolve_launch_action(
                Client::Cursor,
                None,
                Some(PathBuf::from(r"C:\Cursor\Cursor.exe")),
                None,
            ),
            Ok(LaunchAction::GuiOrCmd {
                executable: PathBuf::from(r"C:\Cursor\Cursor.exe"),
                error_message: "无法启动 Cursor IDE",
            })
        );
        assert_eq!(
            resolve_launch_action(
                Client::OpenCode,
                None,
                Some(PathBuf::from(r"C:\OpenCode\OpenCode.exe")),
                Some(PathBuf::from(r"C:\npm\opencode.cmd")),
            ),
            Ok(LaunchAction::GuiOrCmd {
                executable: PathBuf::from(r"C:\OpenCode\OpenCode.exe"),
                error_message: "无法启动 OpenCode 桌面端",
            })
        );
        assert_eq!(
            resolve_launch_action(
                Client::OpenCode,
                None,
                None,
                Some(PathBuf::from(r"C:\npm\opencode.cmd")),
            ),
            Ok(LaunchAction::CliInTerminal {
                executable: PathBuf::from(r"C:\npm\opencode.cmd"),
                title: "OpenCode",
            })
        );
    }
}
