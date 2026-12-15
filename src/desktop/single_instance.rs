const INSTANCE_NAME: &str = "com.korvexor.gateway-desktop.single-instance";

pub struct InstanceGuard {
    _inner: single_instance::SingleInstance,
}

impl InstanceGuard {
    pub fn acquire() -> Result<Option<Self>, String> {
        Self::acquire_named(INSTANCE_NAME)
    }

    fn acquire_named(name: &str) -> Result<Option<Self>, String> {
        let inner = single_instance::SingleInstance::new(name)
            .map_err(|_| "无法检查应用单实例锁".to_string())?;
        if inner.is_single() {
            Ok(Some(Self { _inner: inner }))
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn second_acquire_is_blocked_until_first_guard_drops() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!(
            "com.korvexor.gateway-desktop.test-{}-{unique}",
            std::process::id()
        );

        let first = InstanceGuard::acquire_named(&name)
            .expect("first acquire should succeed")
            .expect("first instance should acquire lock");

        let second =
            InstanceGuard::acquire_named(&name).expect("second acquire check should succeed");
        assert!(second.is_none(), "second instance should be rejected");

        drop(first);

        let third = InstanceGuard::acquire_named(&name)
            .expect("acquire after drop should succeed")
            .expect("lock should be available after drop");
        drop(third);
    }
}
