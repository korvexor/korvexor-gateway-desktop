use super::Client;
use std::path::{Path, PathBuf};
use std::process::Command;

const TERMINATE: &str = r#"
ObjC.import('AppKit');
function run(argv) {
  const target = argv[1];
  const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier($(argv[0]));
  const matched = [];
  for (let index = 0; index < apps.count; index++) {
    const app = apps.objectAtIndex(index);
    if (ObjC.unwrap(app.bundleURL.path) === target) matched.push(app);
  }
  if (matched.length > 1) throw Error('multiple client instances');
  if (matched.length === 0) return;
  const app = matched[0];
  if (!app.terminate) throw Error('client refused quit');
  for (let i = 0; i < 40; i++) {
    if (app.terminated) return;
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
    let quit = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", TERMINATE, bundle])
        .arg(&path)
        .output();
    if !quit.is_ok_and(|output| output.status.success()) {
        return Err("客户端仍在运行，请结束当前任务后重试重启".into());
    }
    let open = Command::new("/usr/bin/open").arg("-a").arg(path).output();
    if !open.is_ok_and(|output| output.status.success()) {
        return Err("系统未能重新启动客户端".into());
    }
    Ok(())
}

pub(super) fn detect(home: &Path, client: Client) -> Result<(), String> {
    app(home, client).map(|_| ())
}
