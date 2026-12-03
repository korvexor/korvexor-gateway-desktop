use super::{AppActivity, Shared};
use gateway_desktop::desktop::Client;
use gateway_desktop::installers::{PreparedInstaller, download_installer};
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tauri::State;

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

type Jobs = Arc<Mutex<BTreeMap<&'static str, Job>>>;

struct Job {
    progress: InstallProgress,
    prepared: Option<PreparedInstaller>,
}

#[derive(Default)]
pub(super) struct InstallerState(Jobs);

impl InstallerState {
    pub(super) fn ensure_update_safe(&self) -> Result<(), String> {
        let jobs = self.0.lock().map_err(|_| "无法读取安装进度")?;
        if jobs.values().any(|job| job.progress.phase == "waiting") {
            return Err("请先完成或结束客户端安装任务".into());
        }
        Ok(())
    }
}

#[tauri::command]
pub(super) fn installer_progress(
    installers: State<'_, InstallerState>,
    client: Client,
) -> Result<Option<InstallProgress>, String> {
    Ok(installers
        .0
        .lock()
        .map_err(|_| "无法读取安装进度")?
        .get(client.id())
        .map(|job| job.progress.clone()))
}

#[tauri::command]
pub(super) async fn prepare_installer(
    desktop: State<'_, Shared>,
    installers: State<'_, InstallerState>,
    activity: State<'_, AppActivity>,
    client: Client,
    key: Option<String>,
) -> Result<InstallProgress, String> {
    let guard = activity.begin()?;
    let desktop = Arc::clone(desktop.inner());
    let jobs = Arc::clone(&installers.0);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let key = {
            let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
            if desktop.is_sandbox() {
                return Err("隔离开发模式不执行实际下载安装".into());
            }
            desktop.download_key(client, key.as_deref())?
        };
        {
            let mut pending = jobs.lock().map_err(|_| "无法记录安装进度")?;
            if pending.get(client.id()).is_some_and(|job| {
                matches!(
                    job.progress.phase.as_str(),
                    "authorizing" | "downloading" | "verifying" | "launching" | "waiting"
                )
            }) {
                return Err("已经有一个此客户端的安装任务正在处理".into());
            }
            pending.insert(
                client.id(),
                Job {
                    progress: InstallProgress::new("authorizing", "正在申请下载授权", 0, None),
                    prepared: None,
                },
            );
        }
        let result = download_installer(client, &key, |phase, received, total| {
            if let Ok(mut pending) = jobs.lock()
                && let Some(job) = pending.get_mut(client.id())
            {
                let message = match phase {
                    "downloading" => "正在下载厂商安装包",
                    "verifying" => "正在校验安装包完整性与签名",
                    _ => "正在申请下载授权",
                };
                job.progress = InstallProgress::new(phase, message, received, total);
            }
        });
        let mut pending = jobs.lock().map_err(|_| "无法记录安装进度")?;
        let job = pending.get_mut(client.id()).ok_or("安装任务已丢失")?;
        match result {
            Ok(package) => {
                job.progress.phase = "ready".into();
                job.progress.message = format!("{} 校验通过，可交给系统安装", package.filename());
                job.prepared = Some(package);
            }
            Err(error) => {
                job.progress.phase = "failed".into();
                job.progress.message = error;
            }
        }
        Ok(job.progress.clone())
    })
    .await
    .map_err(|_| "安装包准备任务异常结束")?
}

#[tauri::command]
pub(super) async fn launch_installer(
    installers: State<'_, InstallerState>,
    activity: State<'_, AppActivity>,
    client: Client,
) -> Result<InstallProgress, String> {
    let guard = activity.begin()?;
    let jobs = Arc::clone(&installers.0);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let package = {
            let mut pending = jobs.lock().map_err(|_| "无法记录安装进度")?;
            let job = pending.get_mut(client.id()).ok_or("请先准备安装包")?;
            if job.progress.phase != "ready" {
                return Err("安装包当前无法启动".into());
            }
            let package = job.prepared.take().ok_or("请先准备安装包")?;
            job.progress.phase = "launching".into();
            job.progress.message = "正在重新核对安装包并打开系统安装流程".into();
            package
        };
        let result = package.launch();
        let mut pending = jobs.lock().map_err(|_| "无法记录安装进度")?;
        let job = pending.get_mut(client.id()).ok_or("安装任务已丢失")?;
        match result {
            Ok(()) => {
                job.progress.phase = "waiting".into();
                job.progress.message = "请在系统界面完成安装，然后点击检查安装".into();
                job.prepared = Some(package);
            }
            Err(error) => {
                job.progress.phase = "failed".into();
                job.progress.message = error;
            }
        }
        Ok(job.progress.clone())
    })
    .await
    .map_err(|_| "系统安装任务异常结束")?
}

#[tauri::command]
pub(super) async fn check_installer(
    desktop: State<'_, Shared>,
    installers: State<'_, InstallerState>,
    activity: State<'_, AppActivity>,
    client: Client,
    cancel: Option<bool>,
) -> Result<InstallProgress, String> {
    let guard = activity.begin()?;
    let desktop = Arc::clone(desktop.inner());
    let jobs = Arc::clone(&installers.0);
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let detected = desktop
            .lock()
            .map_err(|_| "桌面服务不可用")?
            .installed_version(client);
        let mut pending = jobs.lock().map_err(|_| "无法读取安装进度")?;
        let job = pending.get_mut(client.id()).ok_or("未找到安装任务")?;
        if job.progress.phase != "waiting" {
            return Ok(job.progress.clone());
        }
        if cancel == Some(true) {
            job.prepared = None;
            job.progress.phase = "failed".into();
            job.progress.message = "已结束此下载任务，可重新准备安装包".into();
            return Ok(job.progress.clone());
        }
        let version = job.prepared.as_ref().ok_or("安装任务数据不完整")?.version();
        match detected {
            Ok(installed) if installed == version => {
                job.progress.phase = "installed".into();
                job.progress.message = format!("已检测到客户端版本 {installed}");
                job.prepared = None;
            }
            Ok(installed) => {
                job.progress.message =
                    format!("检测到版本 {installed}，等待安装目标版本 {version}");
            }
            Err(_) => {
                job.progress.message = format!("尚未检测到版本 {version}，请完成系统安装后重试");
            }
        }
        Ok(job.progress.clone())
    })
    .await
    .map_err(|_| "客户端安装检查异常结束")?
}
