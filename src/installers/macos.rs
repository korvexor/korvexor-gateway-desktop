use crate::installers::{InstallerGrant, macos_vendor_pin};
use crate::process_output::bounded_output;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

pub(super) fn verify_staged(
    path: &Path,
    _license_path: Option<&Path>,
    product: &str,
    arch: &str,
    grant: &InstallerGrant,
) -> Result<(), String> {
    let (pinned_team, allowed_bundles) =
        macos_vendor_pin(product).ok_or("不支持该 macOS 客户端安装包")?;
    if grant.signer != pinned_team {
        return Err("macOS 安装包的厂商签名不匹配".into());
    }
    let expected_lipo_arch = match arch {
        "arm64" => "arm64",
        "x64" => "x86_64",
        _ => return Err("不支持该 macOS 架构".into()),
    };
    verify(path, grant, pinned_team, allowed_bundles, expected_lipo_arch)
}

fn verify(
    path: &Path,
    grant: &InstallerGrant,
    pinned_team: &str,
    allowed_bundles: &[&str],
    expected_lipo_arch: &str,
) -> Result<(), String> {
    match grant.installer_type.as_str() {
        "dmg" => verify_disk_image(path, grant, pinned_team, allowed_bundles, expected_lipo_arch),
        "pkg" => {
            let signature = checked(
                Command::new("/usr/sbin/pkgutil")
                    .arg("--check-signature")
                    .arg(path),
            )?;
            let identity = format!(" ({pinned_team})");
            if !String::from_utf8_lossy(&signature.stdout)
                .lines()
                .any(|line| {
                    line.contains("Developer ID Installer:") && line.trim_end().ends_with(&identity)
                })
            {
                return Err("macOS 安装包的厂商签名不匹配".into());
            }
            checked(
                Command::new("/usr/sbin/spctl")
                    .args(["--assess", "--type", "install"])
                    .arg(path),
            )?;
            Ok(())
        }
        _ => Err("不支持该 macOS 安装包格式".into()),
    }
}

struct Attachment<'a>(&'a Path);

impl Drop for Attachment<'_> {
    fn drop(&mut self) {
        let _ = bounded_output(
            Command::new("/usr/bin/hdiutil")
                .args(["detach", "-quiet"])
                .arg(self.0),
            Duration::from_secs(15),
        );
    }
}

fn verify_disk_image(
    image: &Path,
    grant: &InstallerGrant,
    pinned_team: &str,
    allowed_bundles: &[&str],
    expected_lipo_arch: &str,
) -> Result<(), String> {
    let mount = tempfile::tempdir().map_err(|_| "无法准备 DMG 检查目录")?;
    checked(
        Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-quiet",
                "-readonly",
                "-nobrowse",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(mount.path())
            .arg(image),
    )?;
    let _attachment = Attachment(mount.path());
    let id = grant
        .bundle_id
        .as_deref()
        .filter(|bundle| allowed_bundles.contains(bundle))
        .ok_or("DMG 缺少受信任的应用标识")?;
    let apps = std::fs::read_dir(mount.path()).map_err(|_| "无法读取 DMG 内容")?;
    let mut candidates = apps.filter_map(Result::ok).filter(|entry| {
        let file = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_dir())
            || file.extension().is_none_or(|ext| ext != "app")
        {
            return false;
        }
        plist::Value::from_file(file.join("Contents/Info.plist"))
            .ok()
            .and_then(|plist| plist.into_dictionary())
            .and_then(|mut plist| plist.remove("CFBundleIdentifier"))
            .and_then(|id| id.into_string())
            .as_deref()
            == Some(id)
    });
    let app = candidates.next().ok_or("DMG 中没有匹配的官方应用")?.path();
    if candidates.next().is_some() {
        return Err("DMG 中有多个同名应用，已取消安装".into());
    }
    let exec_name = plist::Value::from_file(app.join("Contents/Info.plist"))
        .ok()
        .and_then(|plist| plist.into_dictionary())
        .and_then(|mut dict| dict.remove("CFBundleExecutable"))
        .and_then(|v| v.into_string())
        .filter(|name| !name.is_empty() && !name.contains('/') && !name.contains('\\'))
        .ok_or("DMG 应用缺少有效可执行文件标识")?;
    let exec_path = app.join("Contents/MacOS").join(exec_name);
    let lipo = checked(Command::new("/usr/bin/lipo").arg("-archs").arg(&exec_path))?;
    let archs = String::from_utf8_lossy(&lipo.stdout);
    if !archs.split_whitespace().any(|a| a == expected_lipo_arch) {
        return Err("macOS 安装包架构与当前设备不匹配".into());
    }
    checked(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(&app),
    )?;
    let signature = checked(
        Command::new("/usr/bin/codesign")
            .args(["-dv", "--verbose=4"])
            .arg(&app),
    )?;
    let team = format!("TeamIdentifier={pinned_team}");
    if !String::from_utf8_lossy(&signature.stderr)
        .lines()
        .any(|line| line.trim() == team)
    {
        return Err("macOS 应用的厂商签名不匹配".into());
    }
    checked(
        Command::new("/usr/sbin/spctl")
            .args(["--assess", "--type", "execute"])
            .arg(app),
    )?;
    Ok(())
}

fn checked(command: &mut Command) -> Result<Output, String> {
    bounded_output(command.env("LC_ALL", "C"), Duration::from_secs(60))
        .ok()
        .filter(|output| output.status.success())
        .ok_or_else(|| "macOS 无法验证安装包的签名或安全策略".into())
}
