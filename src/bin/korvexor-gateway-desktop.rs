#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    if let Some(code) = credential_mode() {
        std::process::exit(code);
    }

    eprintln!("Korvexor Gateway native UI pending Task 6");
}

#[cfg(all(feature = "live", target_os = "macos", not(debug_assertions)))]
fn bundled_executable() -> Option<std::path::PathBuf> {
    use std::ffi::OsStr;
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let install_dir = bundle.parent()?;
    let system_apps = std::path::Path::new("/Applications").canonicalize().ok();
    let user_apps = std::path::PathBuf::from(std::env::var_os("HOME")?)
        .join("Applications")
        .canonicalize()
        .ok();
    let installed = [system_apps, user_apps]
        .into_iter()
        .flatten()
        .any(|path| path == install_dir);
    (macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension() == Some(OsStr::new("app"))
        && installed)
        .then_some(executable)
}

#[cfg(all(feature = "live", windows, not(debug_assertions)))]
fn bundled_executable() -> Option<std::path::PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let resolved = executable.canonicalize().ok()?;
    if resolved.file_name()? != "korvexor-gateway-desktop.exe" {
        return None;
    }
    let directory = resolved.parent()?;
    if machine_msi_directory().as_deref() == Some(directory) {
        return Some(executable);
    }

    let root = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let allowed = [
        root.join("Programs").join("Korvexor Gateway"),
        root.join("Korvexor Gateway"),
    ];
    allowed
        .into_iter()
        .filter_map(|path| path.canonicalize().ok())
        .any(|path| path == directory)
        .then_some(executable)
}

#[cfg(all(feature = "live", windows, not(debug_assertions)))]
fn machine_msi_directory() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    use winreg::{
        RegKey,
        enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY},
    };

    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let flags = KEY_READ | KEY_WOW64_64KEY;
    let marker = machine
        .open_subkey_with_flags(r"Software\Korvexor\GatewayDesktop\Installer", flags)
        .ok()?;
    let path: String = marker.get_value("InstallPath").ok()?;
    let product_code: String = marker.get_value("ProductCode").ok()?;
    let native_registration = machine
        .open_subkey_with_flags(
            format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{product_code}"),
            flags,
        )
        .ok()?;
    if native_registration
        .get_value::<u32, _>("WindowsInstaller")
        .ok()?
        != 1
    {
        return None;
    }
    let registered: String = native_registration.get_value("InstallLocation").ok()?;
    let path = PathBuf::from(path).canonicalize().ok()?;
    (PathBuf::from(registered).canonicalize().ok()? == path).then_some(path)
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
fn credential_mode() -> Option<i32> {
    use gateway_desktop::desktop::Client;

    let mut args = std::env::args_os().skip(1);
    if args.next()?.as_os_str() != "--credential" {
        return None;
    }
    let client = match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("codex") => Client::Codex,
        Some("claude") => Client::Claude,
        _ => return Some(2),
    };
    if args.next().is_some() || bundled_executable().is_none() {
        return Some(2);
    }
    Some(i32::from(
        gateway_desktop::desktop::emit_credential(client).is_err(),
    ))
}
