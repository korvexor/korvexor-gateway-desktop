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

pub(super) fn app(home: &Path, client: Client) -> Result<(&'static str, PathBuf), String> {
    let variants: &[(&str, &str)] = match client {
        Client::Codex => &[
            ("ChatGPT.app", "com.openai.chat"),
            ("Codex.app", "com.openai.codex"),
        ],
        Client::Claude => &[("Claude.app", "com.anthropic.claudefordesktop")],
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

pub(super) fn reopen(home: &Path, client: Client) -> Result<(), String> {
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

pub(super) fn installed_version(home: &Path, client: Client) -> Result<String, String> {
    let (_, path) = app(home, client)?;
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
        .ok_or_else(|| "无法读取已安装客户端版本".into())
}
