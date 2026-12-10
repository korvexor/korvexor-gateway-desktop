use super::{AppActivity, Shared};
use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, State, ipc::Channel};

const UNAVAILABLE: &str = "此版本或安装方式暂未启用在线更新";

#[derive(Default)]
pub(super) struct UpdateCancel(Arc<AtomicBool>);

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
pub(super) fn cancel_update(cancel: State<'_, UpdateCancel>) {
    cancel.0.store(true, Ordering::Release);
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
                message: format!("可更新到 {}", update.version),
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
    desktop: State<'_, Shared>,
    activity: State<'_, AppActivity>,
    cancel: State<'_, UpdateCancel>,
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
        {
            let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
            desktop.ensure_update_safe()?;
        }
        cancel.0.store(false, Ordering::Release);
        let update = live::check(&updater)
            .await?
            .filter(|update| update.version == version)
            .ok_or("可用版本已变化，请重新检查更新")?;
        live::install(app, update, Arc::clone(&cancel.0), progress).await
    }
    #[cfg(not(all(
        feature = "live",
        any(windows, target_os = "macos"),
        not(debug_assertions)
    )))]
    {
        let _ = (app, desktop, activity, cancel, version, progress);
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
    use gateway_desktop::installers::transfer::CANCELLED_ERROR;
    use reqwest_updater::header::{ACCEPT, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use tauri::{AppHandle, Manager, ipc::Channel};
    use tauri_plugin_updater::{Config, Error, Update, UpdaterExt};
    use url::Url;

    const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024;
    const MAX_UPDATE_DURATION: Duration = Duration::from_secs(600);
    const MAX_CONSECUTIVE_FAILURES: usize = 6;
    const MAX_FULL_RESTARTS: usize = 2;
    const BACKOFF_SECONDS: [u64; 5] = [1, 2, 4, 8, 10];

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

    #[cfg(windows)]
    fn prune_old_update_logs(dir: &std::path::Path, keep: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut logs: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let name = name.to_str()?;
                if !name.starts_with("update-") || !name.ends_with(".log") {
                    return None;
                }
                let path = entry.path();
                let meta = std::fs::symlink_metadata(&path).ok()?;
                if !meta.is_file() || meta.file_type().is_symlink() {
                    return None;
                }
                Some((
                    meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH),
                    path,
                ))
            })
            .collect();
        if logs.len() <= keep {
            return;
        }
        logs.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, stale) in logs.into_iter().skip(keep) {
            let _ = std::fs::remove_file(stale);
        }
    }

    #[cfg(windows)]
    fn windows_update_log_arg(app: &AppHandle) -> Option<String> {
        use std::time::{SystemTime, UNIX_EPOCH};
        let dir = app.path().app_local_data_dir().ok()?.join("logs").join("install");
        std::fs::create_dir_all(&dir).ok()?;
        prune_old_update_logs(&dir, 10);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let path = dir.join(format!("update-{ts}.log"));
        let text = path.to_str()?;
        (!text.contains('"')).then(|| format!("\"{text}\""))
    }

    pub(super) fn updater(app: &AppHandle) -> Result<Option<ChannelUpdater>, String> {
        let Some(channel) = app.try_state::<UpdateChannel>() else {
            return Ok(None);
        };
        let Some(executable) = installed_executable() else {
            return Ok(None);
        };
        let before_exit = app.clone();
        let mut builder = app
            .updater_builder()
            .executable_path(executable)
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .configure_client(|client| {
                client
                    .https_only(true)
                    .connect_timeout(Duration::from_secs(10))
                    .read_timeout(Duration::from_secs(30))
                    .tcp_keepalive(Duration::from_secs(30))
                    .redirect(reqwest_updater::redirect::Policy::none())
            })
            // The custom per-machine MSI leaves relaunch to the installed shortcut.
            .restart_after_install(false)
            .on_before_exit(move || {
                if let Some(window) = before_exit.get_webview_window("main") {
                    let _ = window.destroy();
                }
            });
        #[cfg(windows)]
        {
            builder = builder.installer_arg("REBOOT=ReallySuppress");
            if let Some(log_arg) = windows_update_log_arg(app) {
                builder = builder.installer_args(["/L*V!", &log_arg]);
            }
        }
        let inner = builder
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
            .map_err(|_| "无法检查桌面工具更新，请检查网络或代理设置后重试")?;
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

    async fn sleep_interruptible(duration: Duration, cancel: &Arc<AtomicBool>) -> Result<(), String> {
        let cancel = Arc::clone(cancel);
        tauri::async_runtime::spawn_blocking(move || {
            gateway_desktop::installers::transfer::sleep_interruptible(duration, &cancel)
        })
        .await
        .map_err(|_| "更新等待异常中断")?
    }

    async fn download_resumable(
        update: &Update,
        cancel: &Arc<AtomicBool>,
        progress: &Channel<UpdateProgress>,
    ) -> Result<Vec<u8>, String> {
        let client = reqwest_updater::Client::builder()
            .https_only(true)
            .no_proxy()
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            .tcp_keepalive(Duration::from_secs(30))
            .redirect(reqwest_updater::redirect::Policy::none())
            .build()
            .map_err(|_| "无法建立安全更新连接")?;

        let deadline = Instant::now() + MAX_UPDATE_DURATION;
        let mut bytes: Vec<u8> = Vec::new();
        let mut expected_total: Option<u64> = None;
        let mut etag: Option<String> = None;
        let mut consecutive_failures = 0usize;
        let mut full_restarts = 0usize;
        let mut last_report = Instant::now();

        let _ = progress.send(UpdateProgress {
            phase: "downloading",
            downloaded: 0,
            total: None,
        });

        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(CANCELLED_ERROR.into());
            }
            if Instant::now() >= deadline {
                return Err("下载桌面工具更新超时，请稍后重试".into());
            }
            let offset = bytes.len() as u64;
            let mut request = client
                .get(update.download_url.clone())
                .header(ACCEPT, "application/octet-stream")
                .header("Accept-Encoding", "identity");
            if offset > 0 {
                request = request.header(RANGE, format!("bytes={offset}-"));
                if let Some(tag) = &etag {
                    request = request.header(IF_RANGE, tag);
                }
            }

            let response = match request.send().await {
                Ok(response) => response,
                Err(_) => {
                    consecutive_failures += 1;
                    if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                        return Err("无法下载桌面工具更新包，请检查网络或代理设置后重试".into());
                    }
                    let delay = Duration::from_secs(
                        BACKOFF_SECONDS[(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
                    );
                    sleep_interruptible(delay, cancel).await?;
                    continue;
                }
            };

            let status = response.status().as_u16();
            if matches!(status, 502 | 503 | 504) {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("无法下载桌面工具更新包，请稍后重试".into());
                }
                let delay = Duration::from_secs(
                    BACKOFF_SECONDS[(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
                );
                sleep_interruptible(delay, cancel).await?;
                continue;
            }

            let content_range = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|value| value.to_str().ok());
            let content_length = response.content_length();
            let response_etag = response
                .headers()
                .get(ETAG)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);

            match policy::validate_update_response(
                status,
                offset,
                expected_total,
                content_range,
                content_length,
                MAX_UPDATE_BYTES,
            )? {
                policy::UpdateRangePlan::Append { total } => {
                    if expected_total.is_none() {
                        expected_total = total;
                    }
                    if etag.is_none() {
                        etag = response_etag;
                    }
                }
                policy::UpdateRangePlan::RestartFromZero { total } => {
                    full_restarts += 1;
                    if full_restarts > MAX_FULL_RESTARTS {
                        return Err("更新包下载多次重置，请稍后重试".into());
                    }
                    bytes.clear();
                    expected_total = total;
                    etag = response_etag;
                }
            }

            let mut response = response;
            let mut made_progress = false;
            let mut stream_failed = false;
            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err(CANCELLED_ERROR.into());
                }
                match response.chunk().await {
                    Ok(Some(chunk)) => {
                        if bytes.len() as u64 + chunk.len() as u64 > MAX_UPDATE_BYTES {
                            return Err("更新包长度超出安全上限".into());
                        }
                        if expected_total
                            .is_some_and(|total| bytes.len() as u64 + chunk.len() as u64 > total)
                        {
                            return Err("更新包长度与清单响应不一致".into());
                        }
                        bytes.extend_from_slice(&chunk);
                        made_progress = true;
                        let downloaded = bytes.len() as u64;
                        if last_report.elapsed() >= Duration::from_millis(125)
                            || expected_total == Some(downloaded)
                        {
                            let _ = progress.send(UpdateProgress {
                                phase: "downloading",
                                downloaded,
                                total: expected_total,
                            });
                            last_report = Instant::now();
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        stream_failed = true;
                        break;
                    }
                }
            }

            let downloaded = bytes.len() as u64;
            if !stream_failed && expected_total.is_none_or(|total| downloaded == total) && downloaded > 0 {
                return Ok(bytes);
            }
            if made_progress {
                consecutive_failures = 0;
                sleep_interruptible(Duration::from_millis(250), cancel).await?;
            } else {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("无法下载桌面工具更新包，请稍后重试".into());
                }
                let delay = Duration::from_secs(
                    BACKOFF_SECONDS[(consecutive_failures - 1).min(BACKOFF_SECONDS.len() - 1)],
                );
                sleep_interruptible(delay, cancel).await?;
            }
        }
    }

    pub(super) async fn install(
        app: AppHandle,
        update: Update,
        cancel: Arc<AtomicBool>,
        progress: Channel<UpdateProgress>,
    ) -> Result<(), String> {
        let bytes = download_resumable(&update, &cancel, &progress).await?;
        let downloaded = bytes.len() as u64;
        update.verify(&bytes).map_err(|error| match error {
            Error::Minisign(_)
            | Error::Base64(_)
            | Error::SignatureUtf8(_)
            | Error::SignedVersionMismatch { .. }
            | Error::MissingSignedVersion => "更新包签名校验失败，已停止更新",
            _ => "更新包校验失败，已停止更新",
        })?;
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED_ERROR.into());
        }
        let _ = progress.send(UpdateProgress {
            phase: "installing",
            downloaded,
            total: Some(downloaded),
        });
        tauri::async_runtime::spawn_blocking(move || update.install(bytes))
            .await
            .map_err(|_| "更新任务异常结束")?
            .map_err(|error| match error {
                Error::PreviousAppNotRestored(previous) => {
                    format!("更新未完成，上一版本保存在 {}", previous.display())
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
        if !policy::matches_registered_msi(&executable, &super::super::machine_msi_directory()?) {
            return None;
        }
        Some(executable)
    }
}
