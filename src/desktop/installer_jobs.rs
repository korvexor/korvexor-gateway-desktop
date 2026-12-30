use crate::desktop::account_service::AccountRuntime;
use crate::desktop::{Client, Desktop};
#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
use crate::installers::download_installer_with_refresh;
#[cfg(all(
    feature = "live",
    any(windows, target_os = "macos"),
    not(debug_assertions)
))]
use crate::installers::transfer::CANCELLED_ERROR;
use crate::installers::{SavedInstaller, latest_saved_installer};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InstallProgress {
    pub phase: String,
    pub message: String,
    pub received: u64,
    pub total: Option<u64>,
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
    #[cfg_attr(not(feature = "desktop"), allow(dead_code))]
    saved: Option<SavedInstaller>,
    cancel: Option<Arc<AtomicBool>>,
}

#[derive(Clone, Default)]
pub struct InstallerJobs(Arc<Mutex<BTreeMap<&'static str, Job>>>);

fn is_active_phase(phase: &str) -> bool {
    matches!(phase, "authorizing" | "downloading" | "verifying")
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

impl InstallerJobs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ensure_update_safe(&self) -> Result<(), String> {
        let jobs = self.0.lock().map_err(|_| "无法读取下载进度")?;
        if jobs.values().any(|job| is_active_phase(&job.progress.phase)) {
            return Err("请先等待客户端下载完成".into());
        }
        Ok(())
    }

    pub fn progress(
        &self,
        downloads_dir: Option<&Path>,
        client: Client,
    ) -> Result<Option<InstallProgress>, String> {
        {
            let pending = self.0.lock().map_err(|_| "无法读取下载进度")?;
            if let Some(job) = pending.get(client.id()) {
                return Ok(Some(job.progress.clone()));
            }
        }
        let Some(downloads) = downloads_dir else {
            return Ok(None);
        };
        let Some(saved) = latest_saved_installer(downloads, client.id()) else {
            return Ok(None);
        };
        let progress = ready_progress(&saved);
        let mut pending = self.0.lock().map_err(|_| "无法读取下载进度")?;
        let entry = pending.entry(client.id()).or_insert_with(|| Job {
            progress: progress.clone(),
            saved: Some(saved),
            cancel: None,
        });
        Ok(Some(entry.progress.clone()))
    }

    pub fn cancel(&self, client: Client) -> Result<bool, String> {
        let mut pending = self.0.lock().map_err(|_| "无法读取下载状态")?;
        if let Some(job) = pending.get_mut(client.id())
            && let Some(cancel) = &job.cancel
            && is_active_phase(&job.progress.phase)
        {
            cancel.store(true, Ordering::Release);
            job.progress.message = "正在取消下载".into();
            return Ok(true);
        }
        Ok(false)
    }

    #[cfg(feature = "desktop")]
    pub fn open(
        &self,
        downloads_dir: Option<&Path>,
        client: Client,
    ) -> Result<InstallProgress, String> {
        let cached = {
            let pending = self.0.lock().map_err(|_| "无法读取下载记录")?;
            if let Some(job) = pending.get(client.id()) {
                if is_active_phase(&job.progress.phase) {
                    return Err("请等待当前下载完成后再打开文件夹".into());
                }
                job.saved
                    .as_ref()
                    .map(|saved| (saved.directory.clone(), job.progress.clone()))
            } else {
                None
            }
        };

        let (directory, progress) = if let Some((dir, progress)) = cached
            && dir.is_dir()
        {
            (dir, progress)
        } else {
            let downloads = downloads_dir.ok_or("无法定位系统下载文件夹")?;
            let saved = latest_saved_installer(downloads, client.id())
                .ok_or("下载文件夹已被移动，请从系统下载目录查找，或重新下载")?;
            let dir = saved.directory.clone();
            let progress = ready_progress(&saved);
            {
                let mut pending = self.0.lock().map_err(|_| "无法读取下载记录")?;
                if pending
                    .get(client.id())
                    .is_some_and(|job| is_active_phase(&job.progress.phase))
                {
                    return Err("请等待当前下载完成后再打开文件夹".into());
                }
                pending.insert(
                    client.id(),
                    Job {
                        progress: progress.clone(),
                        saved: Some(saved),
                        cancel: None,
                    },
                );
            }
            (dir, progress)
        };

        open::that_detached(&directory).map_err(|_| "无法打开下载文件夹")?;
        Ok(progress)
    }

    pub fn prepare<F>(
        &self,
        desktop: &Arc<Mutex<Desktop>>,
        account: &AccountRuntime,
        downloads_dir: &Path,
        client: Client,
        key: Option<&str>,
        mut on_progress: F,
    ) -> Result<InstallProgress, String>
    where
        F: FnMut(InstallProgress),
    {
        {
            let desktop = desktop.lock().map_err(|_| "桌面服务不可用")?;
            if desktop.is_sandbox() {
                return Err("隔离开发模式不执行实际下载".into());
            }
        }

        #[cfg(not(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        )))]
        {
            let _ = (account, downloads_dir, client, key, &mut on_progress);
            Err("隔离开发模式不执行实际下载".into())
        }

        #[cfg(all(
            feature = "live",
            any(windows, target_os = "macos"),
            not(debug_assertions)
        ))]
        {
            let cancel = Arc::new(AtomicBool::new(false));
            let initial_progress = InstallProgress::new("authorizing", "正在准备下载", 0, None);
            let previous_job = {
                let mut pending = self.0.lock().map_err(|_| "无法记录下载进度")?;
                if pending
                    .get(client.id())
                    .is_some_and(|job| is_active_phase(&job.progress.phase))
                {
                    return Err("此客户端正在下载".into());
                }
                pending.insert(
                    client.id(),
                    Job {
                        progress: initial_progress.clone(),
                        saved: None,
                        cancel: Some(Arc::clone(&cancel)),
                    },
                )
            };
            on_progress(initial_progress);

            let state_store = desktop.lock().ok().map(|d| d.state_store());
            let history_id = state_store
                .as_ref()
                .and_then(|store| store.record_download_start(client.id()).ok());

            let key = match account.resolve_live_download_key(desktop, client, key) {
                Ok(key) => key,
                Err(error) => {
                    if let (Some(store), Some(id)) = (&state_store, history_id) {
                        let _ = store.record_download_finish(
                            id,
                            None,
                            None,
                            "failed",
                            None,
                            Some(&error),
                        );
                    }
                    if let Some(store) = &state_store {
                        let _ = store.record_diagnostic_event(
                            &crate::storage::NewDiagnosticEvent {
                                level: "error".into(),
                                component: "download".into(),
                                error_code: "DOWNLOAD_AUTH_KEY_FAILED".into(),
                                message: error.clone(),
                                client: Some(client.id().to_owned()),
                                http_status: None,
                                latency_ms: None,
                            },
                        );
                    }
                    if let Ok(mut pending) = self.0.lock() {
                        match previous_job {
                            Some(prev) => {
                                pending.insert(client.id(), prev);
                            }
                            None => {
                                pending.remove(client.id());
                            }
                        }
                    }
                    return Err(error);
                }
            };

            let result = download_installer_with_refresh(
                client,
                &key,
                || account.refresh_live_download_key(client),
                downloads_dir,
                Arc::clone(&cancel),
                |phase, received, total| {
                    let message = if cancel.load(Ordering::Acquire) {
                        "正在取消下载"
                    } else {
                        match phase {
                            "downloading" => "正在下载官方安装文件",
                            "verifying" => "正在校验并保存文件",
                            _ => "正在准备下载",
                        }
                    };
                    let progress = InstallProgress::new(phase, message, received, total);
                    if let Ok(mut pending) = self.0.lock()
                        && let Some(job) = pending.get_mut(client.id())
                    {
                        job.progress = progress.clone();
                    }
                    on_progress(progress);
                },
            );

            let final_progress = {
                let mut pending = self.0.lock().map_err(|_| "无法记录下载进度")?;
                let job = pending.get_mut(client.id()).ok_or("下载任务已丢失")?;
                job.cancel = None;
                match result {
                    Ok(saved) => {
                        if let (Some(store), Some(id)) = (&state_store, history_id) {
                            let dir_str = saved.directory.display().to_string();
                            let _ = store.record_download_finish(
                                id,
                                Some(&saved.version),
                                None,
                                "ready",
                                Some(&dir_str),
                                None,
                            );
                        }
                        job.progress = ready_progress(&saved);
                        job.saved = Some(saved);
                    }
                    Err(error) if error == CANCELLED_ERROR => {
                        if let (Some(store), Some(id)) = (&state_store, history_id) {
                            let _ = store.record_download_finish(
                                id,
                                None,
                                None,
                                "cancelled",
                                None,
                                None,
                            );
                        }
                        job.progress.phase = "cancelled".into();
                        job.progress.message = "已取消本次下载。".into();
                    }
                    Err(error) => {
                        if let (Some(store), Some(id)) = (&state_store, history_id) {
                            let _ = store.record_download_finish(
                                id,
                                None,
                                None,
                                "failed",
                                None,
                                Some(&error),
                            );
                        }
                        if let Some(store) = &state_store {
                            let _ = store.record_diagnostic_event(
                                &crate::storage::NewDiagnosticEvent {
                                    level: "error".into(),
                                    component: "download".into(),
                                    error_code: "DOWNLOAD_FAILED".into(),
                                    message: error.clone(),
                                    client: Some(client.id().to_owned()),
                                    http_status: None,
                                    latency_ms: None,
                                },
                            );
                        }
                        job.progress.phase = "failed".into();
                        job.progress.message = error;
                    }
                }
                job.progress.clone()
            };
            on_progress(final_progress.clone());
            Ok(final_progress)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installers::{InstallerGrant, save_verified_installer};
    use std::io::Cursor;
    use std::sync::mpsc;

    fn sample_grant(version: &str) -> InstallerGrant {
        InstallerGrant {
            download_url: "https://dl.korvexor.com/v1/installers/claude/windows/x64/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            download_token: "test-ticket".into(),
            filename: "Claude.msix".into(),
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            size_bytes: 3,
            installer_type: "msix".into(),
            signer: "0123456789abcdef".repeat(4),
            version: version.into(),
            bundle_id: None,
        }
    }

    #[test]
    fn ensure_update_safe_blocks_active_phases_and_allows_non_active() {
        let jobs = InstallerJobs::new();
        assert!(jobs.ensure_update_safe().is_ok());

        for phase in ["authorizing", "downloading", "verifying"] {
            jobs.0.lock().unwrap().insert(
                Client::Codex.id(),
                Job {
                    progress: InstallProgress::new(phase, "working", 0, None),
                    saved: None,
                    cancel: Some(Arc::new(AtomicBool::new(false))),
                },
            );
            let err = jobs
                .ensure_update_safe()
                .expect_err("active download phase must block update");
            assert_eq!(err, "请先等待客户端下载完成");
        }

        for phase in ["ready", "failed", "cancelled"] {
            jobs.0.lock().unwrap().insert(
                Client::Codex.id(),
                Job {
                    progress: InstallProgress::new(phase, "done", 0, None),
                    saved: None,
                    cancel: None,
                },
            );
            assert!(
                jobs.ensure_update_safe().is_ok(),
                "non-active phase {phase} should allow update"
            );
        }
    }

    #[test]
    fn cancel_sets_flag_and_message_when_active_and_returns_false_when_idle() {
        let jobs = InstallerJobs::new();
        assert!(!jobs.cancel(Client::Codex).expect("idle cancel ok"));

        let cancel_flag = Arc::new(AtomicBool::new(false));
        jobs.0.lock().unwrap().insert(
            Client::Codex.id(),
            Job {
                progress: InstallProgress::new(
                    "downloading",
                    "正在下载官方安装文件",
                    10,
                    Some(100),
                ),
                saved: None,
                cancel: Some(Arc::clone(&cancel_flag)),
            },
        );

        assert!(jobs.cancel(Client::Codex).expect("active cancel ok"));
        assert!(cancel_flag.load(Ordering::Acquire));
        let progress = jobs
            .progress(None, Client::Codex)
            .expect("progress ok")
            .expect("job present");
        assert_eq!(progress.message, "正在取消下载");

        // Non-active job cannot be cancelled even if a stale flag existed.
        jobs.0.lock().unwrap().insert(
            Client::Claude.id(),
            Job {
                progress: InstallProgress::new("ready", "done", 0, None),
                saved: None,
                cancel: None,
            },
        );
        assert!(!jobs.cancel(Client::Claude).expect("ready cancel ok"));
    }

    #[test]
    fn progress_discovers_saved_installer_on_disk_and_caches_ready_status() {
        let downloads = tempfile::tempdir().expect("temp downloads dir");
        let jobs = InstallerJobs::new();

        assert_eq!(
            jobs.progress(Some(downloads.path()), Client::Claude)
                .expect("empty progress ok"),
            None
        );

        let saved = save_verified_installer(
            Cursor::new(b"abc"),
            &sample_grant("2.3.4"),
            downloads.path(),
        )
        .expect("save verified installer");

        let discovered = jobs
            .progress(Some(downloads.path()), Client::Claude)
            .expect("progress discovery ok")
            .expect("saved installer should be discovered");
        assert_eq!(discovered.phase, "ready");
        assert!(discovered.message.contains("2.3.4"));
        assert!(
            discovered
                .message
                .contains(&saved.directory.display().to_string())
        );

        // Cached in memory even without passing downloads_dir again.
        let cached = jobs
            .progress(None, Client::Claude)
            .expect("cached progress ok")
            .expect("cached job present");
        assert_eq!(cached, discovered);
    }

    #[test]
    fn prepare_rejects_sandbox_and_accepts_non_sync_fn_mut_callback() {
        let desktop = Arc::new(Mutex::new(
            Desktop::sandbox().expect("sandbox desktop should initialize"),
        ));
        let account = AccountRuntime::new();
        let downloads = tempfile::tempdir().expect("temp downloads dir");
        let jobs = InstallerJobs::new();
        let (tx, _rx) = mpsc::channel::<InstallProgress>();
        let mut count = 0usize;

        // `tx` is `!Sync` and `count` is mutably borrowed, verifying the `FnMut` bound.
        let err = jobs
            .prepare(
                &desktop,
                &account,
                downloads.path(),
                Client::Codex,
                None,
                |progress| {
                    count += 1;
                    let _ = tx.send(progress);
                },
            )
            .expect_err("sandbox prepare must fail");
        assert_eq!(err, "隔离开发模式不执行实际下载");
        assert_eq!(count, 0);
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn open_reports_missing_downloads_dir_or_moved_installer() {
        let jobs = InstallerJobs::new();
        let err = jobs
            .open(None, Client::Claude)
            .expect_err("missing downloads dir should fail");
        assert_eq!(err, "无法定位系统下载文件夹");

        let empty_downloads = tempfile::tempdir().expect("temp downloads dir");
        let err = jobs
            .open(Some(empty_downloads.path()), Client::Claude)
            .expect_err("missing saved installer should fail");
        assert_eq!(err, "下载文件夹已被移动，请从系统下载目录查找，或重新下载");
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn open_refuses_while_download_is_active_without_clobbering_job() {
        let downloads = tempfile::tempdir().expect("temp downloads dir");
        save_verified_installer(
            Cursor::new(b"abc"),
            &sample_grant("2.3.4"),
            downloads.path(),
        )
        .expect("save verified installer");

        let jobs = InstallerJobs::new();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        jobs.0.lock().unwrap().insert(
            Client::Claude.id(),
            Job {
                progress: InstallProgress::new(
                    "downloading",
                    "正在下载官方安装文件",
                    42,
                    Some(100),
                ),
                saved: None,
                cancel: Some(Arc::clone(&cancel_flag)),
            },
        );

        let err = jobs
            .open(Some(downloads.path()), Client::Claude)
            .expect_err("open must fail while active download is running");
        assert_eq!(err, "请等待当前下载完成后再打开文件夹");

        let progress = jobs
            .progress(None, Client::Claude)
            .expect("progress ok")
            .expect("active job preserved");
        assert_eq!(progress.phase, "downloading");
        assert_eq!(progress.received, 42);
        assert!(jobs.cancel(Client::Claude).expect("cancel handle intact"));
        assert!(cancel_flag.load(Ordering::Acquire));
    }
}
