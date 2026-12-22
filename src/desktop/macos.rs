use super::Client;
use crate::process_output::bounded_output;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const MANAGE_APP: &str = r#"
ObjC.import('AppKit');
function run(argv) {
  const target = argv[1];
  function running() {
    const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier($(argv[0]));
    const matched = [];
    for (let index = 0; index < apps.count; index++) {
      const app = apps.objectAtIndex(index);
      if (ObjC.unwrap(app.bundleURL.URLByResolvingSymlinksInPath.path) !== target) {
        throw Error('a different client copy is running');
      }
      matched.push(app);
    }
    return matched;
  }
  if (argv[2] === 'wait') {
    for (let index = 0; index < 80; index++) {
      const apps = running();
      if (apps.length === 1 && String(apps[0].processIdentifier) !== argv[3]) return;
      $.NSThread.sleepForTimeInterval(0.25);
    }
    throw Error('new client not detected');
  }
  const matched = running();
  if (matched.length > 1) throw Error('multiple client instances');
  if (matched.length === 0) return 'none';
  const app = matched[0];
  const pid = String(app.processIdentifier);
  if (!app.terminate) throw Error('client refused quit');
  for (let i = 0; i < 48; i++) {
    if (running().length === 0) return pid;
    $.NSThread.sleepForTimeInterval(0.25);
  }
  throw Error('client is still active');
}
"#;

pub(super) struct Detection {
    pub(super) version: String,
    pub(super) desktop_app_installed: bool,
}

pub(super) fn app(home: &Path, client: Client) -> Result<(&'static str, PathBuf), String> {
    let variants: &[(&str, &str)] = match client {
        Client::Codex => &[
            ("ChatGPT.app", "com.openai.chat"),
            ("Codex.app", "com.openai.codex"),
        ],
        Client::Claude => &[("Claude.app", "com.anthropic.claudefordesktop")],
        Client::Cursor => &[("Cursor.app", "com.todesktop.230313mzl4w4u92")],
        Client::OpenCode => &[("OpenCode.app", "ai.opencode.desktop")],
        Client::ClaudeCode => return Err("Claude Code 为命令行客户端".into()),
    };
    for &(name, bundle) in variants {
        for directory in [PathBuf::from("/Applications"), home.join("Applications")] {
            let path = directory.join(name);
            let info = path.join("Contents/Info.plist");
            if let Ok(plist::Value::Dictionary(plist)) = plist::Value::from_file(info) {
                let actual = plist
                    .get("CFBundleIdentifier")
                    .and_then(plist::Value::as_string);
                if actual == Some(bundle) {
                    return Ok((bundle, path));
                }
            }
        }
    }
    Err("未找到支持的官方客户端安装".into())
}

fn read_bundle_version(path: &Path) -> Option<String> {
    plist::Value::from_file(path.join("Contents/Info.plist"))
        .ok()
        .and_then(|value| {
            value
                .as_dictionary()
                .and_then(|info| info.get("CFBundleShortVersionString"))
                .and_then(plist::Value::as_string)
                .map(str::to_owned)
        })
        .filter(|version| !version.is_empty())
}

fn find_cli_in_paths(binary: &str, extra: &[PathBuf]) -> Option<PathBuf> {
    if let Some(path_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(binary);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    extra.iter().find(|path| path.is_file()).cloned()
}

fn cli_version(executable: &Path) -> Option<String> {
    let output = bounded_output(
        Command::new(executable).arg("--version"),
        Duration::from_secs(4),
    )
    .ok()
    .filter(|out| out.status.success())?;
    let text = String::from_utf8_lossy(&output.stdout);
    extract_semver(&text).or_else(|| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        extract_semver(&stderr)
    })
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

pub(super) fn detect(home: &Path, client: Client) -> Result<Detection, String> {
    match client {
        Client::Codex => {
            if let Ok((_, path)) = app(home, Client::Codex)
                && let Some(version) = read_bundle_version(&path)
            {
                return Ok(Detection {
                    version,
                    desktop_app_installed: true,
                });
            }
            let extra = [
                PathBuf::from("/opt/homebrew/bin/codex"),
                PathBuf::from("/usr/local/bin/codex"),
                home.join(".local/bin/codex"),
            ];
            if let Some(bin) = find_cli_in_paths("codex", &extra) {
                let version = cli_version(&bin).unwrap_or_else(|| "CLI".into());
                return Ok(Detection {
                    version,
                    desktop_app_installed: false,
                });
            }
            Err("未找到 Codex 桌面版或命令行客户端".into())
        }
        Client::Claude => {
            let (_, path) = app(home, Client::Claude)?;
            let version =
                read_bundle_version(&path).ok_or_else(|| "无法读取已安装客户端版本".to_string())?;
            Ok(Detection {
                version,
                desktop_app_installed: true,
            })
        }
        Client::ClaudeCode => {
            let extra = [
                PathBuf::from("/opt/homebrew/bin/claude"),
                PathBuf::from("/usr/local/bin/claude"),
                home.join(".local/bin/claude"),
            ];
            let bin = find_cli_in_paths("claude", &extra)
                .ok_or_else(|| "未检测到 Claude Code CLI".to_string())?;
            let version = cli_version(&bin).unwrap_or_else(|| "CLI".into());
            Ok(Detection {
                version,
                desktop_app_installed: false,
            })
        }
        Client::Cursor => {
            let (_, path) = app(home, Client::Cursor)?;
            let version = read_bundle_version(&path).unwrap_or_else(|| "Installed".into());
            Ok(Detection {
                version,
                desktop_app_installed: true,
            })
        }
        Client::OpenCode => {
            let extra = [
                PathBuf::from("/opt/homebrew/bin/opencode"),
                PathBuf::from("/usr/local/bin/opencode"),
                home.join(".opencode/bin/opencode"),
                home.join(".bun/bin/opencode"),
                home.join(".local/bin/opencode"),
            ];
            if let Some(bin) = find_cli_in_paths("opencode", &extra) {
                let version = cli_version(&bin).unwrap_or_else(|| "CLI".into());
                return Ok(Detection {
                    version,
                    desktop_app_installed: false,
                });
            }
            if let Ok((_, path)) = app(home, Client::OpenCode) {
                let version = read_bundle_version(&path).unwrap_or_else(|| "Desktop".into());
                return Ok(Detection {
                    version,
                    desktop_app_installed: true,
                });
            }
            Err("未检测到 OpenCode CLI 或桌面端".into())
        }
    }
}

pub(super) fn reopen(home: &Path, client: Client) -> Result<(), String> {
    if !client.supports_restart() {
        return Ok(());
    }
    let (bundle, path) = app(home, client)?;
    let path = path.canonicalize().map_err(|_| "找不到已安装的客户端")?;
    let quit = bounded_output(
        Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", MANAGE_APP, bundle])
            .arg(&path)
            .arg("quit"),
        Duration::from_secs(16),
    )
    .ok()
    .filter(|output| output.status.success())
    .ok_or("客户端仍在运行或检测到其他安装，无法确认已退出")?;
    let previous = String::from_utf8_lossy(&quit.stdout);
    let open = bounded_output(
        Command::new("/usr/bin/open").arg("-a").arg(&path),
        Duration::from_secs(8),
    );
    if !open.is_ok_and(|output| output.status.success()) {
        return Err("系统未能重新启动客户端".into());
    }
    let ready = bounded_output(
        Command::new("/usr/bin/osascript")
            .args(["-l", "JavaScript", "-e", MANAGE_APP, bundle])
            .arg(&path)
            .args(["wait", previous.trim()]),
        Duration::from_secs(24),
    );
    if !ready.is_ok_and(|output| output.status.success()) {
        return Err("已请求打开客户端，暂未检测到新的客户端进程".into());
    }
    Ok(())
}

pub(super) fn launch_client(home: &Path, client: Client) -> Result<(), String> {
    let (_, path) = app(home, client)?;
    let status = bounded_output(
        Command::new("/usr/bin/open").arg("-a").arg(&path),
        Duration::from_secs(8),
    )
    .map_err(|_| "无法启动客户端".to_string())?;
    if status.status.success() {
        Ok(())
    } else {
        Err("系统未能打开客户端应用".into())
    }
}
