#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gateway_desktop::desktop::Desktop;
use gateway_desktop::desktop::autostart::{self, AUTOSTART_ARG};
use gateway_desktop::desktop::paths;
use gateway_desktop::desktop::settings;
use gateway_desktop::desktop::single_instance::InstanceGuard;
use gateway_desktop::desktop::updater::InstallOutcome;
use gateway_desktop::ui::{
    theme,
    view::{GatewayApp, StartupHydration},
};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

fn is_autostart_launch() -> bool {
    std::env::args_os().skip(1).any(|arg| arg == AUTOSTART_ARG)
}

fn main() -> ExitCode {
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    if let Some(code) = credential_mode() {
        std::process::exit(code);
    }

    let mut instance_guard = match InstanceGuard::acquire() {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => {
            if !is_autostart_launch() {
                gateway_desktop::desktop::single_instance::wake_existing_window();
            }
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };

    let (desktop, installed_executable) = match init_desktop() {
        Ok(pair) => pair,
        Err(error) => {
            eprintln!("{error}");
            drop(instance_guard.take());
            return ExitCode::FAILURE;
        }
    };

    let initial_settings = settings::load_settings(desktop.is_sandbox());
    let start_minimized = is_autostart_launch() && initial_settings.start_minimized_on_autostart;
    let data_dir_display = if desktop.is_sandbox() {
        desktop.data_dir().display().to_string()
    } else {
        paths::data_root_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| desktop.data_dir().display().to_string())
    };
    let hydration = StartupHydration {
        sandbox: desktop.is_sandbox(),
        settings: initial_settings,
        autostart: autostart::query_autostart(installed_executable.as_deref()),
        cached_email: desktop.cached_account_email(),
        data_dir_display,
        start_minimized,
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Korvexor Gateway")
        .with_inner_size([1040.0, 680.0])
        .with_min_inner_size([900.0, 600.0])
        .with_resizable(true)
        .with_decorations(false)
        .with_maximize_button(true);
    if start_minimized {
        viewport = viewport.with_active(false);
    }
    if let Some(icon) = theme::load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: wgpu_configuration(),
        ..Default::default()
    };

    let desktop = Arc::new(Mutex::new(desktop));
    let install_outcome: Arc<Mutex<Option<InstallOutcome>>> = Arc::new(Mutex::new(None));
    let outcome_for_app = Arc::clone(&install_outcome);

    let run_result = eframe::run_native(
        "Korvexor Gateway",
        options,
        Box::new(move |cc| {
            Ok(Box::new(GatewayApp::new(
                cc,
                desktop,
                installed_executable,
                outcome_for_app,
                hydration,
            )))
        }),
    );

    drop(instance_guard.take());

    if let Err(error) = run_result {
        eprintln!("Korvexor Gateway UI exited with error: {error}");
        return ExitCode::FAILURE;
    }

    #[cfg(target_os = "macos")]
    if let Ok(mut slot) = install_outcome.lock()
        && let Some(InstallOutcome::MacosBundleReplaced(app_path)) = slot.take()
    {
        let _ = gateway_desktop::desktop::updater::relaunch_macos_app(&app_path);
    }
    #[cfg(windows)]
    if let Ok(mut slot) = install_outcome.lock()
        && let Some(InstallOutcome::WindowsInstallerHandoff(handoff)) = slot.take()
    {
        let _ = gateway_desktop::desktop::updater::launch_windows_installer_handoff(&handoff);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = install_outcome;

    ExitCode::SUCCESS
}

fn adapter_sort_key(
    device_type: eframe::wgpu::DeviceType,
    backend: eframe::wgpu::Backend,
    power_preference: eframe::wgpu::PowerPreference,
) -> (u8, u8) {
    use eframe::wgpu::{Backend, DeviceType, PowerPreference};

    let device_rank = match (device_type, power_preference) {
        (DeviceType::IntegratedGpu, PowerPreference::LowPower) => 0,
        (DeviceType::DiscreteGpu, PowerPreference::LowPower) => 1,
        (DeviceType::DiscreteGpu, _) => 0,
        (DeviceType::IntegratedGpu, _) => 1,
        (DeviceType::VirtualGpu, _) => 2,
        (DeviceType::Cpu, _) => 3,
        (DeviceType::Other, _) => 4,
    };
    let backend_rank = match backend {
        Backend::Metal | Backend::Dx12 => 0,
        Backend::Vulkan => 1,
        Backend::Gl => 2,
        _ => 3,
    };
    (device_rank, backend_rank)
}

fn wgpu_configuration() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::{egui_wgpu, wgpu};

    let mut setup = egui_wgpu::WgpuSetupCreateNew::default();
    setup.instance_descriptor.backends =
        wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY);
    let power_preference = setup.power_preference;
    let preferred_adapter = std::env::var("WGPU_ADAPTER_NAME")
        .ok()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());

    setup.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        let mut candidates: Vec<&wgpu::Adapter> = adapters
            .iter()
            .filter(|adapter| {
                surface.is_none_or(|s| {
                    adapter.is_surface_supported(s)
                        && !s.get_capabilities(adapter).formats.is_empty()
                })
            })
            .collect();

        candidates.sort_by_key(|adapter| {
            let info = adapter.get_info();
            adapter_sort_key(info.device_type, info.backend, power_preference)
        });

        if let Some(needle) = preferred_adapter.as_deref() {
            return candidates
                .into_iter()
                .find(|adapter| adapter.get_info().name.to_ascii_lowercase().contains(needle))
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "No surface-compatible wgpu adapter matched WGPU_ADAPTER_NAME={needle:?}"
                    )
                });
        }

        candidates
            .into_iter()
            .next()
            .cloned()
            .ok_or_else(|| "No surface-compatible wgpu adapter found".to_string())
    }));

    egui_wgpu::WgpuConfiguration {
        wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

fn init_desktop() -> Result<(Desktop, Option<PathBuf>), String> {
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    if let Some(executable) = bundled_executable() {
        let _ = gateway_desktop::desktop::paths::migrate_legacy_data_if_needed();
        let home = gateway_desktop::desktop::paths::home_dir()?;
        let data = gateway_desktop::desktop::paths::data_root_dir()?;
        let desktop = Desktop::installed(home, data, executable.clone())?;
        return Ok((desktop, Some(executable)));
    }

    Ok((Desktop::sandbox()?, None))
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

#[cfg(test)]
mod tests {
    use super::adapter_sort_key;
    use eframe::wgpu::{Backend, DeviceType, PowerPreference};

    #[test]
    fn prefers_hardware_and_native_backends_over_warp_and_gl() {
        let discrete_dx12 = adapter_sort_key(
            DeviceType::DiscreteGpu,
            Backend::Dx12,
            PowerPreference::HighPerformance,
        );
        let integrated_dx12 = adapter_sort_key(
            DeviceType::IntegratedGpu,
            Backend::Dx12,
            PowerPreference::HighPerformance,
        );
        let discrete_vulkan = adapter_sort_key(
            DeviceType::DiscreteGpu,
            Backend::Vulkan,
            PowerPreference::HighPerformance,
        );
        let warp_dx12 = adapter_sort_key(
            DeviceType::Cpu,
            Backend::Dx12,
            PowerPreference::HighPerformance,
        );
        let unknown_gl = adapter_sort_key(
            DeviceType::Other,
            Backend::Gl,
            PowerPreference::HighPerformance,
        );

        assert!(discrete_dx12 < discrete_vulkan);
        assert!(discrete_vulkan < integrated_dx12);
        assert!(integrated_dx12 < warp_dx12);
        assert!(warp_dx12 < unknown_gl);
    }

    #[test]
    fn low_power_preference_prioritizes_integrated_gpu() {
        let integrated_metal = adapter_sort_key(
            DeviceType::IntegratedGpu,
            Backend::Metal,
            PowerPreference::LowPower,
        );
        let discrete_metal = adapter_sort_key(
            DeviceType::DiscreteGpu,
            Backend::Metal,
            PowerPreference::LowPower,
        );

        assert!(integrated_metal < discrete_metal);
    }
}
