use super::{AppActivity, Shared};
use gateway_desktop::desktop::Client;
use gateway_desktop::installers::transfer::CANCELLED_ERROR;
use gateway_desktop::installers::{SavedInstaller, download_installer, latest_saved_installer};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Manager, State};

#[derive(Clone, Serialize)]
pub(super) struct InstallProgress {
    phase: String,
    message: String,
    received: u64,
    total: Option<u64>,
}

impl InstallProgress {
    fn new(phase: &str, message: &str, received: u64, total: Option<u64>) -> Self {
        Self {
            phase: phase.into(),
            message: message.into(),
            received,
            total,
        }
    }
}

struct Job {
    progress: InstallProgress,
    saved: Option<SavedInstaller>,
    cancel: Option<Arc<AtomicBool>>,
}
type Jobs = Arc<Mutex<BTreeMap<&'static str, Job>>>;

#[derive(Default)]
pub(super) struct InstallerState(Jobs);

impl InstallerState {
    pub(super) fn ensure_update_safe(&self) -> Result<(), String> {
        let jobs = self.0.lock().map_err(|_| "无法读取下载进度")?;
        if jobs.values().any(|job| {
            matches!(
                job.progress.phase.as_str(),
                "authorizing" | "downloading" | "verifying"
            )
        }) {
            return Err("请先等待客户端下载完成".into());
        }
        Ok(())
    }
}

fn ready_progress(saved: &SavedInstaller) -> InstallProgress {
    InstallProgress::new(
        "ready",
        &format!(
            "版本 {} 已保存到 {}。打开文件夹后手动安装。",
            saved.version,
            saved.directory.display()
        ),
        0,
        None,
    )
}

#[tauri::command]
pub(super) fn installer_progress(
    app: tauri::AppHandle,
    installers: State<'_, InstallerState>,
    client: Client,
) -> Result<Option<InstallProgress>, String> {
    {
        let pending = installers.0.lock().map_err(|_| "无法读取下载进度")?;
        if let Some(job) = pending.get(client.id()) {
            return Ok(Some(job.progress.clone()));
        }
    }
    let Ok(downloads) = app.path().download_dir() else {
        return Ok(None);
    };
    let Some(saved) = latest_saved_installer(&downloads, client.id()) else {
        return Ok(None);
    };
    let progress = ready_progress(&saved);
    let mut pending = installers.0.lock().map_err(|_| "无法读取下载进度")?;
    let entry = pending.entry(client.id()).or_insert_with(|| Job {
        progress: progress.clone(),
        saved: Some(saved),
        cancel: None,
    });
    Ok(Some(entry.progress.clone()))
}

#[tauri::command]
pub(super) fn cancel_installer(
    installers: State<'_, InstallerState>,
    client: Client,
) -> Result<bool, String> {
    let mut pending = installers.0.lock().map_err(|_| "无法读取下载状态")?;
    if let Some(job) = pending.get_mut(client.id())
        && let Some(cancel) = &job.cancel
        && matches!(
            job.progress.phase.as_str(),
            "authorizing" | "downloading" | "verifying"
        )
    {
        cancel.store(true, Ordering::Release);
        job.progress.message = "正在取消下载".into();
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub(super) async fn prepare_installer(
    app: tauri::AppHandle,
    desktop: State<'_, Shared>,
    account: State<'_, super::account_commands::AccountState>,
    installers: State<'_, InstallerState>,
    activity: State<'_, AppActivity>,
    client: Client,
    key: Option<String>,
) -> Result<InstallProgress, String> {
    let guard = activity.begin()?;
    let downloads = app
        .path()
        .download_dir()
        .map_err(|_| "无法定位系统下载文件夹")?;
    let desktop = Arc::clone(desktop.inner());
    let account = account.inner().clone();
    let jobs = Arc::clone(&installers.0);
    let _guard = guard;
    let key = tauri::async_runtime::spawn_blocking(move || {
        {
            let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
            if desktop.is_sandbox() {
                return Err("隔离开发模式不执行实际下载".into());
            }
        }
        account.resolve_live_download_key(&desktop, client, key.as_deref())
    })
    .await
    .map_err(|_| "下载任务异常结束")??;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut pending = jobs.lock().map_err(|_| "无法记录下载进度")?;
        if pending.get(client.id()).is_some_and(|job| {
            matches!(
                job.progress.phase.as_str(),
                "authorizing" | "downloading" | "verifying"
            )
        }) {
            return Err("此客户端正在下载".into());
        }
        pending.insert(
            client.id(),
            Job {
                progress: InstallProgress::new("authorizing", "正在准备下载", 0, None),
                saved: None,
                cancel: Some(Arc::clone(&cancel)),
            },
        );
    }
    let jobs_progress = Arc::clone(&jobs);
    let cancel_progress = Arc::clone(&cancel);
    let result = tauri::async_runtime::spawn_blocking(move || {
        download_installer(
            client,
            &key,
            &downloads,
            cancel,
            move |phase, received, total| {
                if let Ok(mut pending) = jobs_progress.lock()
                    && let Some(job) = pending.get_mut(client.id())
                {
                    let message = if cancel_progress.load(Ordering::Acquire) {
                        "正在取消下载"
                    } else {
                        match phase {
                            "downloading" => "正在下载官方安装文件",
                            "verifying" => "正在校验并保存文件",
                            _ => "正在准备下载",
                        }
                    };
                    job.progress = InstallProgress::new(phase, message, received, total);
                }
            },
        )
    })
    .await
    .unwrap_or_else(|_| Err("下载任务异常结束".into()));
    let mut pending = jobs.lock().map_err(|_| "无法记录下载进度")?;
    let job = pending.get_mut(client.id()).ok_or("下载任务已丢失")?;
    job.cancel = None;
    match result {
        Ok(saved) => {
            job.progress = ready_progress(&saved);
            job.saved = Some(saved);
        }
        Err(error) if error == CANCELLED_ERROR => {
            job.progress.phase = "cancelled".into();
            job.progress.message = "已取消本次下载。".into();
        }
        Err(error) => {
            job.progress.phase = "failed".into();
            job.progress.message = error;
        }
    }
    Ok(job.progress.clone())
}

#[tauri::command]
pub(super) fn open_installer(
    app: tauri::AppHandle,
    installers: State<'_, InstallerState>,
    client: Client,
) -> Result<InstallProgress, String> {
    let mut pending = installers.0.lock().map_err(|_| "无法读取下载记录")?;
    let existing_dir = pending
        .get(client.id())
        .and_then(|job| job.saved.as_ref())
        .map(|saved| saved.directory.clone());
    let directory = match existing_dir {
        Some(dir) if dir.is_dir() => dir,
        _ => {
            let downloads = app
                .path()
                .download_dir()
                .map_err(|_| "无法定位系统下载文件夹")?;
            let saved = latest_saved_installer(&downloads, client.id())
                .ok_or("下载文件夹已被移动，请从系统下载目录查找，或重新下载")?;
            let dir = saved.directory.clone();
            let progress = ready_progress(&saved);
            pending.insert(
                client.id(),
                Job {
                    progress,
                    saved: Some(saved),
                    cancel: None,
                },
            );
            dir
        }
    };
    open::that_detached(&directory).map_err(|_| "无法打开下载文件夹")?;
    Ok(pending
        .get(client.id())
        .expect("saved job present")
        .progress
        .clone())
}
