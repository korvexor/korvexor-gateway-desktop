#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gateway_desktop::desktop::{Action, Client, Desktop, Status};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Manager, State};

type Shared = Arc<Mutex<Desktop>>;

#[derive(Default)]
struct AppActivity(Arc<AtomicBool>);

struct ActivityGuard(Arc<AtomicBool>);

impl AppActivity {
    fn begin(&self) -> Result<ActivityGuard, String> {
        self.0
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map_err(|_| "请等待当前操作完成".to_string())?;
        Ok(ActivityGuard(Arc::clone(&self.0)))
    }

    fn in_progress(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
#[path = "../desktop/install_commands.rs"]
mod install_commands;

#[path = "../desktop/account_commands.rs"]
mod account_commands;

#[path = "../desktop/update_commands.rs"]
mod update_commands;

#[tauri::command]
async fn status(state: State<'_, Shared>) -> Result<Status, String> {
    let desktop = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        Ok(desktop.lock().map_err(|_| "桌面服务不可用")?.status())
    })
    .await
    .map_err(|_| "无法读取客户端状态")?
}

#[tauri::command]
async fn operate(
    state: State<'_, Shared>,
    activity: State<'_, AppActivity>,
    client: Client,
    action: String,
    key: Option<String>,
) -> Result<Action, String> {
    let guard = activity.begin()?;
    let desktop = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let mut desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
        match action.as_str() {
            "apply" => match key.as_deref() {
                Some(key) => desktop.apply(client, key),
                None => desktop.apply_using_saved_key(client),
            },
            "restore" => desktop.restore(client),
            "restart" => Ok(desktop.restart(client)),
            "test_key" => desktop.test_key(client),
            "test_inference" => desktop.test_inference(client),
            "update_key" => {
                desktop.update_key(client, key.as_deref().ok_or("请输入新的 Gateway API Key")?)
            }
            "confirm_import" => desktop.confirm_manual_import(client),
            "confirm_restore" => desktop.confirm_manual_restore(client),
            _ => Err("不支持的操作".into()),
        }
    })
    .await
    .map_err(|_| "桌面操作未完成")?
}

#[tauri::command]
fn open_download(client: Client) -> Result<(), String> {
    open::that(client.download()).map_err(|_| "无法打开官方下载页面".into())
}

#[tauri::command]
fn open_website() -> Result<(), String> {
    open::that("https://www.korvexor.com/").map_err(|_| "无法打开 Korvexor 官网".into())
}

#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn main() {
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    if let Some(code) = credential_mode() {
        std::process::exit(code);
    }

    let builder = tauri::Builder::default();
    #[cfg(any(windows, target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }));

    let builder = builder
        .manage(AppActivity::default())
        .manage(account_commands::AccountState::default())
        .manage(update_commands::UpdateCancel::default())
        .setup(|app| {
            app.manage(Arc::new(Mutex::new(create_desktop(app)?)));
            update_commands::configure(app.handle())?;
            Ok(())
        });
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    let builder = builder
        .manage(install_commands::InstallerState::default())
        .invoke_handler(tauri::generate_handler![
            status,
            operate,
            open_download,
            open_website,
            app_version,
            account_commands::account_summary,
            account_commands::account_register,
            account_commands::account_verify_email,
            account_commands::account_resend_code,
            account_commands::account_login,
            account_commands::account_logout,
            account_commands::account_auto_apply,
            account_commands::open_account_link,
            update_commands::check_update,
            update_commands::install_update,
            update_commands::cancel_update,
            install_commands::installer_progress,
            install_commands::prepare_installer,
            install_commands::cancel_installer,
            install_commands::open_installer
        ]);
    #[cfg(not(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        status,
        operate,
        open_download,
        open_website,
        app_version,
        account_commands::account_summary,
        account_commands::account_register,
        account_commands::account_verify_email,
        account_commands::account_resend_code,
        account_commands::account_login,
        account_commands::account_logout,
        account_commands::account_auto_apply,
        account_commands::open_account_link,
        update_commands::check_update,
        update_commands::install_update,
        update_commands::cancel_update
    ]);
    let app = builder
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.state::<AppActivity>().in_progress()
            {
                api.prevent_close();
            }
        })
        .build(tauri::generate_context!())
        .expect("无法启动 Korvexor Gateway");
    app.run(|app, event| {
        if let tauri::RunEvent::ExitRequested {
            code: None, api, ..
        } = event
            && app.state::<AppActivity>().in_progress()
        {
            api.prevent_exit();
        }
    });
}

fn create_desktop(_app: &tauri::App) -> Result<Desktop, Box<dyn std::error::Error>> {
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    if let Some(executable) = bundled_executable() {
        return Ok(Desktop::installed(
            _app.path().home_dir()?,
            _app.path().app_data_dir()?,
            executable,
        )?);
    }
    Ok(Desktop::sandbox()?)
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
