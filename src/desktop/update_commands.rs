use super::AppActivity;
use serde::Serialize;
use tauri::{AppHandle, State, ipc::Channel};

const UNAVAILABLE: &str = "此版本或安装方式暂未启用在线升级";

#[derive(Serialize)]
pub(super) struct UpdateStatus {
    state: &'static str,
    version: String,
    message: String,
}

#[derive(Serialize)]
pub(super) struct UpdateProgress {
    phase: &'static str,
    downloaded: u64,
    total: Option<u64>,
}

pub(super) fn configure(_app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    live::configure(_app)?;
    Ok(())
}

#[tauri::command]
pub(super) async fn check_update(app: AppHandle) -> Result<UpdateStatus, String> {
    let current = app.package_info().version.to_string();
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    if let Some(updater) = live::updater(&app)? {
        return Ok(match live::check(&updater).await? {
            Some(update) => UpdateStatus {
                state: "available",
                message: format!("可升级到 {}", update.version),
                version: update.version,
            },
            None => UpdateStatus {
                state: "current",
                version: current,
                message: "当前暂无可用更新".into(),
            },
        });
    }
    Ok(UpdateStatus {
        state: "unavailable",
        version: current,
        message: UNAVAILABLE.into(),
    })
}

#[tauri::command]
pub(super) async fn install_update(
    app: AppHandle,
    activity: State<'_, AppActivity>,
    version: String,
    progress: Channel<UpdateProgress>,
) -> Result<(), String> {
    #[cfg(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    ))]
    {
        use tauri::Manager;
        let updater = live::updater(&app)?.ok_or(UNAVAILABLE)?;
        let _operation = activity.begin()?;
        app.state::<super::install_commands::InstallerState>()
            .ensure_update_safe()?;
        let update = live::check(&updater)
            .await?
            .filter(|update| update.version == version)
            .ok_or("可用版本已变化，请重新检查更新")?;
        live::install(app, update, progress).await
    }
    #[cfg(not(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )))]
    {
        let _ = (app, activity, version, progress);
        Err(UNAVAILABLE.into())
    }
}

#[cfg(any(
    test,
    all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )
))]
#[path = "update_policy.rs"]
mod policy;

#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
mod live {
    use super::{UpdateProgress, policy};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Manager, ipc::Channel};
    use tauri_plugin_updater::{Config, Error, Update, UpdaterExt};
    use url::Url;

    struct UpdateChannel(Url);

    pub(super) fn configure(app: &AppHandle) -> tauri::Result<()> {
        if let Some(config) = app.config().plugins.0.get("updater")
            && let Ok(config) = serde_json::from_value::<Config>(config.clone())
            && !config.pubkey.trim().is_empty()
            && config.require_signed_version
            && !config.allow_downgrades
            && !config.dangerous_insecure_transport_protocol
            && !config.dangerous_accept_invalid_certs
            && !config.dangerous_accept_invalid_hostnames
            && let [endpoint] = config.endpoints.as_slice()
            && policy::is_manifest(endpoint)
            && platform_artifact().is_some()
        {
            app.plugin(tauri_plugin_updater::Builder::new().build())?;
            app.manage(UpdateChannel(endpoint.clone()));
        }
        Ok(())
    }

    pub(super) struct ChannelUpdater {
        inner: tauri_plugin_updater::Updater,
        endpoint: Url,
    }

    pub(super) fn updater(app: &AppHandle) -> Result<Option<ChannelUpdater>, String> {
        let Some(channel) = app.try_state::<UpdateChannel>() else {
            return Ok(None);
        };
        let Some(executable) = installed_executable() else {
            return Ok(None);
        };
        let inner = app
            .updater_builder()
            .executable_path(executable)
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .configure_client(|client| {
                client
                    .https_only(true)
                    .connect_timeout(Duration::from_secs(10))
                    .redirect(reqwest_updater::redirect::Policy::none())
            })
            // The custom per-user MSI leaves relaunch to the installed shortcut.
            .restart_after_install(false)
            .build()
            .map_err(|_| "无法初始化桌面工具更新")?;
        Ok(Some(ChannelUpdater {
            inner,
            endpoint: channel.0.clone(),
        }))
    }

    pub(super) async fn check(updater: &ChannelUpdater) -> Result<Option<Update>, String> {
        let update = updater
            .inner
            .check()
            .await
            .map_err(|_| "无法检查桌面工具更新，请稍后重试")?;
        if let Some(update) = &update
            && (update.signature.trim().is_empty()
                || !platform_artifact().is_some_and(|platform| {
                    policy::artifact_matches(
                        &updater.endpoint,
                        &update.download_url,
                        &update.version,
                        platform,
                    )
                }))
        {
            return Err("更新清单中的安装包地址或签名无效".into());
        }
        Ok(update)
    }

    pub(super) async fn install(
        app: AppHandle,
        mut update: Update,
        progress: Channel<UpdateProgress>,
    ) -> Result<(), String> {
        update.timeout = Some(Duration::from_secs(300));
        let mut downloaded = 0;
        let mut last_report = Instant::now();
        let _ = progress.send(UpdateProgress {
            phase: "downloading",
            downloaded,
            total: None,
        });
        let bytes = update
            .download(
                |size, total| {
                    downloaded += size as u64;
                    if last_report.elapsed() >= Duration::from_millis(125)
                        || total == Some(downloaded)
                    {
                        let _ = progress.send(UpdateProgress {
                            phase: "downloading",
                            downloaded,
                            total,
                        });
                        last_report = Instant::now();
                    }
                },
                || {},
            )
            .await
            .map_err(|error| match error {
                Error::Minisign(_)
                | Error::Base64(_)
                | Error::SignatureUtf8(_)
                | Error::SignedVersionMismatch { .. }
                | Error::MissingSignedVersion => "更新包签名校验失败，已停止升级",
                _ => "无法下载桌面工具更新包，请稍后重试",
            })?;
        let _ = progress.send(UpdateProgress {
            phase: "installing",
            downloaded,
            total: Some(downloaded),
        });
        tauri::async_runtime::spawn_blocking(move || update.install(bytes))
            .await
            .map_err(|_| "升级任务异常结束")?
            .map_err(|error| match error {
                Error::PreviousAppNotRestored(previous) => {
                    format!("升级未完成，上一版本保存在 {}", previous.display())
                }
                _ => "无法安装桌面工具更新，请关闭其他实例后重试".into(),
            })?;
        #[cfg(target_os = "macos")]
        app.request_restart();
        #[cfg(windows)]
        let _ = app;
        Ok(())
    }

    fn platform_artifact() -> Option<&'static str> {
        policy::platform_artifact(std::env::consts::OS, std::env::consts::ARCH)
    }

    fn installed_executable() -> Option<PathBuf> {
        let executable = super::super::bundled_executable()?;
        #[cfg(windows)]
        {
            use winreg::{
                RegKey,
                enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY},
            };
            let product = RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey_with_flags(
                    r"Software\Korvexor\GatewayDesktop\Installer",
                    KEY_READ | KEY_WOW64_64KEY,
                )
                .ok()?;
            let registered: String = product.get_value("InstallPath").ok()?;
            let installed = PathBuf::from(registered).canonicalize().ok()?;
            if Some(installed.as_path()) != executable.parent() {
                return None;
            }
        }
        Some(executable)
    }
}
