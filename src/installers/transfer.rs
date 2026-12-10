use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const CANCELLED_ERROR: &str = "下载已取消";
pub const MAX_CONSECUTIVE_FAILURES: usize = 8;
pub const MAX_TOKEN_RENEWALS: usize = 12;
pub const MAX_DOWNLOAD_DURATION: Duration = Duration::from_secs(3600);

const BACKOFF_SECONDS: [u64; 7] = [1, 2, 4, 8, 10, 10, 10];

pub enum AttemptOutcome {
    Progress(u64),
    TransientError,
    RenewToken,
    Fatal(String),
}

pub fn backoff_delay(consecutive_failures: usize) -> Duration {
    let index = consecutive_failures
        .saturating_sub(1)
        .min(BACKOFF_SECONDS.len() - 1);
    Duration::from_secs(BACKOFF_SECONDS[index])
}

pub fn sleep_interruptible(duration: Duration, cancel: &AtomicBool) -> Result<(), String> {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED_ERROR.into());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(Duration::from_millis(100)));
    }
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED_ERROR.into());
    }
    Ok(())
}

/// Drive a resumable byte transfer with bounded total time, exponential backoff on
/// transient failures, and independent token renewals that do not burn network retries.
pub fn drive_resumable_transfer<A, R, S>(
    total_size: u64,
    max_duration: Duration,
    cancel: &AtomicBool,
    mut attempt: A,
    mut renew: R,
    mut sleep: S,
) -> Result<(), String>
where
    A: FnMut(u64) -> AttemptOutcome,
    R: FnMut() -> Result<(), String>,
    S: FnMut(Duration) -> Result<(), String>,
{
    let deadline = Instant::now() + max_duration;
    let mut received = 0u64;
    let mut consecutive_failures = 0usize;
    let mut renewals = 0usize;

    while received < total_size {
        if cancel.load(Ordering::Acquire) {
            return Err(CANCELLED_ERROR.into());
        }
        if Instant::now() >= deadline {
            return Err("安装包下载超时，请检查网络后重新下载".into());
        }
        match attempt(received) {
            AttemptOutcome::Progress(bytes) => {
                received = received
                    .checked_add(bytes)
                    .ok_or_else(|| "下载内容超出授权的长度".to_string())?;
                if received > total_size {
                    return Err("下载内容超出授权的长度".into());
                }
                if bytes > 0 {
                    consecutive_failures = 0;
                    if received < total_size {
                        sleep(Duration::from_millis(250))?;
                    }
                } else {
                    consecutive_failures += 1;
                    if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                        return Err("安装包下载多次中断，请检查网络后重新下载".into());
                    }
                    sleep(backoff_delay(consecutive_failures))?;
                }
            }
            AttemptOutcome::TransientError => {
                consecutive_failures += 1;
                if consecutive_failures >= MAX_CONSECUTIVE_FAILURES {
                    return Err("安装包下载多次中断，请检查网络后重新下载".into());
                }
                sleep(backoff_delay(consecutive_failures))?;
            }
            AttemptOutcome::RenewToken => {
                if renewals >= MAX_TOKEN_RENEWALS {
                    return Err("下载授权续期次数已达上限，请重新下载".into());
                }
                renew()?;
                renewals += 1;
            }
            AttemptOutcome::Fatal(message) => return Err(message),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_renewals_do_not_consume_network_retry_budget() {
        let cancel = AtomicBool::new(false);
        let mut step = 0usize;
        let mut renewed = 0usize;
        let mut sleeps = Vec::new();
        let result = drive_resumable_transfer(
            100,
            Duration::from_secs(60),
            &cancel,
            |offset| {
                step += 1;
                match step {
                    1 => AttemptOutcome::Progress(20),
                    2..=5 => AttemptOutcome::RenewToken,
                    6 => {
                        assert_eq!(offset, 20);
                        AttemptOutcome::TransientError
                    }
                    7 => AttemptOutcome::Progress(80),
                    _ => unreachable!(),
                }
            },
            || {
                renewed += 1;
                Ok(())
            },
            |delay| {
                sleeps.push(delay);
                Ok(())
            },
        );
        assert!(result.is_ok());
        assert_eq!(renewed, 4);
        assert_eq!(
            sleeps,
            vec![Duration::from_millis(250), Duration::from_secs(1)]
        );
    }

    #[test]
    fn forward_progress_resets_consecutive_failure_counter() {
        let cancel = AtomicBool::new(false);
        let mut received_chunks = 0u64;
        let mut fail_streak = 0usize;
        let mut total_failures = 0usize;
        let result = drive_resumable_transfer(
            50,
            Duration::from_secs(60),
            &cancel,
            |_offset| {
                if fail_streak < 4 {
                    fail_streak += 1;
                    total_failures += 1;
                    AttemptOutcome::TransientError
                } else {
                    fail_streak = 0;
                    received_chunks += 10;
                    AttemptOutcome::Progress(10)
                }
            },
            || Ok(()),
            |_| Ok(()),
        );
        assert!(result.is_ok());
        assert_eq!(received_chunks, 50);
        assert_eq!(total_failures, 20);
    }

    #[test]
    fn aborts_after_max_consecutive_failures_with_exponential_backoff() {
        let cancel = AtomicBool::new(false);
        let mut delays = Vec::new();
        let err = drive_resumable_transfer(
            100,
            Duration::from_secs(60),
            &cancel,
            |_| AttemptOutcome::TransientError,
            || Ok(()),
            |delay| {
                delays.push(delay.as_secs());
                Ok(())
            },
        )
        .unwrap_err();
        assert!(err.contains("多次中断"));
        assert_eq!(delays, vec![1, 2, 4, 8, 10, 10, 10]);
    }

    #[test]
    fn stops_immediately_when_cancelled() {
        let cancel = AtomicBool::new(false);
        let mut attempts = 0usize;
        let err = drive_resumable_transfer(
            100,
            Duration::from_secs(60),
            &cancel,
            |_| {
                attempts += 1;
                cancel.store(true, Ordering::Release);
                AttemptOutcome::TransientError
            },
            || Ok(()),
            |delay| sleep_interruptible(delay, &cancel),
        )
        .unwrap_err();
        assert_eq!(err, CANCELLED_ERROR);
        assert_eq!(attempts, 1);
    }

    #[test]
    fn enforces_renewal_cap_and_propagates_artifact_mismatch() {
        let cancel = AtomicBool::new(false);
        let err = drive_resumable_transfer(
            100,
            Duration::from_secs(60),
            &cancel,
            |_| AttemptOutcome::RenewToken,
            || Ok(()),
            |_| Ok(()),
        )
        .unwrap_err();
        assert!(err.contains("续期次数"));

        let mismatch = drive_resumable_transfer(
            100,
            Duration::from_secs(60),
            &cancel,
            |_| AttemptOutcome::RenewToken,
            || Err("下载目录已更新".into()),
            |_| Ok(()),
        )
        .unwrap_err();
        assert_eq!(mismatch, "下载目录已更新");
    }
}
