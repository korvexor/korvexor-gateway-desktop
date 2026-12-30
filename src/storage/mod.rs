pub mod crypto;
pub mod redact;

use crate::account::{AccountSession, AccountSummary, AuthOrigin, parse_jwt_claims};
use crate::desktop::paths;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const STATE_DB_FILENAME: &str = "state.db";
pub const MAX_DIAGNOSTIC_EVENTS: i64 = 500;
pub const DIAGNOSTIC_EVENT_RETENTION_SECS: i64 = 7 * 24 * 60 * 60;
pub const MAX_REPORT_EVENTS: usize = 100;
pub const MAX_REPORT_CLIENTS: usize = 5;
pub const MAX_REPORT_BYTES: usize = 60 * 1024;

const SCHEMA_VERSION_1: i64 = 1;
const META_INSTALL_ID: &str = "install_id";

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Formats a Unix timestamp (seconds since 1970-01-01T00:00:00Z) as an RFC3339 UTC string.
pub fn format_unix_rfc3339(secs: i64) -> String {
    let clamped = secs.max(0);
    let days = clamped / 86_400;
    let rem = clamped % 86_400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticClientSummaryItem {
    pub client_id: String,
    pub installed: bool,
    pub managed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticEventItem {
    pub ts: String,
    pub level: String,
    pub category: String,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticReportPayload {
    pub schema_version: u32,
    pub consent_mode: String,
    pub install_id: String,
    pub app_version: String,
    pub os: String,
    pub os_version: String,
    pub arch: String,
    pub locale: String,
    pub client_summary: Vec<DiagnosticClientSummaryItem>,
    pub events: Vec<DiagnosticEventItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticReportPreview {
    pub payload_json: String,
    pub payload_bytes: usize,
    pub event_count: usize,
    pub install_id: String,
    pub consent_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticReportUploadResult {
    pub report_id: String,
    pub expires_at: Option<String>,
}

fn generate_uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadHistoryEntry {
    pub id: i64,
    pub client_id: String,
    pub version: Option<String>,
    pub sha256: Option<String>,
    pub status: String,
    pub file_path: Option<String>,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewDiagnosticEvent {
    pub level: String,
    pub component: String,
    pub error_code: String,
    pub message: String,
    pub client: Option<String>,
    pub http_status: Option<u16>,
    pub latency_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticEventRow {
    pub id: i64,
    pub created_at: i64,
    pub level: String,
    pub component: String,
    pub error_code: String,
    pub message: String,
    pub client: Option<String>,
    pub http_status: Option<u16>,
    pub latency_ms: Option<u64>,
    pub app_version: String,
    pub os_version: String,
}

pub struct StateStore {
    conn: Mutex<Connection>,
}

static LIVE_STORE: OnceLock<Result<Arc<StateStore>, String>> = OnceLock::new();

pub fn live_state_db_path() -> Result<PathBuf, String> {
    Ok(paths::data_root_dir()?.join(STATE_DB_FILENAME))
}

/// Returns the process-wide SQLite3 `StateStore` backed by `<data_root_dir>/state.db`.
pub fn live_state_store() -> Result<Arc<StateStore>, String> {
    LIVE_STORE
        .get_or_init(|| {
            let path = live_state_db_path()?;
            StateStore::open(&path).map(Arc::new)
        })
        .clone()
}

pub fn os_version_label() -> String {
    #[cfg(windows)]
    {
        "windows".to_owned()
    }
    #[cfg(target_os = "macos")]
    {
        "macos".to_owned()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::env::consts::OS.to_owned()
    }
}

impl StateStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| "无法创建本地状态数据库目录")?;
        }
        let conn = Connection::open(path).map_err(|_| "无法打开本地状态数据库")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        Self::initialize(conn, true)
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|_| "无法初始化内存状态数据库")?;
        Self::initialize(conn, false)
    }

    fn initialize(conn: Connection, file_backed: bool) -> Result<Self, String> {
        if file_backed {
            let _ = conn.pragma_update(None, "journal_mode", "WAL");
        }
        conn.pragma_update(None, "synchronous", "FULL")
            .map_err(|_| "无法配置本地状态数据库同步模式")?;
        conn.pragma_update(None, "busy_timeout", 5000i64)
            .map_err(|_| "无法配置本地状态数据库超时")?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(|_| "无法启用本地状态数据库外键约束")?;

        let store = Self {
            conn: Mutex::new(conn),
        };
        store.migrate()?;
        let _ = store.prune_diagnostic_events();
        Ok(store)
    }

    fn migrate(&self) -> Result<(), String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );",
        )
        .map_err(|_| "无法初始化数据库迁移记录")?;

        let current_version: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .map_err(|_| "无法读取数据库迁移版本")?;

        if current_version < SCHEMA_VERSION_1 {
            let tx = conn
                .transaction()
                .map_err(|_| "无法启动数据库迁移事务")?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS app_meta (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS account_session (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    email TEXT NOT NULL,
                    auth_origin TEXT NOT NULL,
                    access_token_enc BLOB NOT NULL,
                    refresh_token_enc BLOB NOT NULL,
                    access_exp INTEGER,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS account_summary_cache (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    summary_json TEXT NOT NULL,
                    fetched_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS download_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    client_id TEXT NOT NULL,
                    version TEXT,
                    sha256 TEXT,
                    status TEXT NOT NULL,
                    file_path TEXT,
                    error TEXT,
                    started_at INTEGER NOT NULL,
                    finished_at INTEGER
                );
                CREATE TABLE IF NOT EXISTS diagnostic_events (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    created_at INTEGER NOT NULL,
                    level TEXT NOT NULL,
                    component TEXT NOT NULL,
                    error_code TEXT NOT NULL,
                    message TEXT NOT NULL,
                    client TEXT,
                    http_status INTEGER,
                    latency_ms INTEGER,
                    app_version TEXT NOT NULL,
                    os_version TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_diagnostic_events_created_at
                    ON diagnostic_events (created_at);
                CREATE INDEX IF NOT EXISTS idx_download_history_started_at
                    ON download_history (started_at DESC);",
            )
            .map_err(|_| "无法创建本地状态数据库表结构")?;
            tx.execute(
                "INSERT OR REPLACE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![SCHEMA_VERSION_1, unix_now_secs()],
            )
            .map_err(|_| "无法写入数据库迁移版本")?;
            tx.commit().map_err(|_| "无法提交数据库迁移事务")?;
        }
        Ok(())
    }

    pub fn install_id(&self) -> Result<String, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let existing: Option<String> = conn
            .query_row(
                "SELECT value FROM app_meta WHERE key = ?1",
                params![META_INSTALL_ID],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| "无法读取安装标识")?;
        if let Some(id) = existing.filter(|v| !v.trim().is_empty()) {
            return Ok(id);
        }
        let id = generate_uuid_v4();
        conn.execute(
            "INSERT OR REPLACE INTO app_meta (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![META_INSTALL_ID, &id, unix_now_secs()],
        )
        .map_err(|_| "无法保存安装标识")?;
        Ok(id)
    }

    pub fn rotate_install_id(&self) -> Result<String, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let id = generate_uuid_v4();
        conn.execute(
            "INSERT OR REPLACE INTO app_meta (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![META_INSTALL_ID, &id, unix_now_secs()],
        )
        .map_err(|_| "无法轮换安装标识")?;
        Ok(id)
    }

    /// Atomically saves the account session (both encrypted tokens + metadata) in a single
    /// SQLite transaction so refresh token rotation can never half-write.
    pub fn save_session(&self, session: &AccountSession) -> Result<(), String> {
        let access = session.access_token.trim();
        let refresh = session.refresh_token.trim();
        if access.is_empty() || refresh.is_empty() {
            return Err("无法保存不完整的账号凭据".into());
        }
        let access_enc = crypto::protect_bytes(access.as_bytes())?;
        let refresh_enc = crypto::protect_bytes(refresh.as_bytes())?;
        let access_exp = parse_jwt_claims(access).map(|c| c.exp as i64);
        let email = session.email.trim();
        let origin = session.auth_origin.as_storage();

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|_| "无法启动会话写入事务")?;
        tx.execute(
            "INSERT OR REPLACE INTO account_session
                (id, email, auth_origin, access_token_enc, refresh_token_enc, access_exp, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)",
            params![email, origin, access_enc, refresh_enc, access_exp, unix_now_secs()],
        )
        .map_err(|_| "无法保存账号会话")?;
        tx.commit().map_err(|_| "无法提交账号会话")?;
        Ok(())
    }

    pub fn read_session(&self) -> Result<Option<AccountSession>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let row: Option<(String, String, Vec<u8>, Vec<u8>)> = conn
            .query_row(
                "SELECT email, auth_origin, access_token_enc, refresh_token_enc
                 FROM account_session WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|_| "无法读取账号会话")?;

        let Some((email, origin, access_enc, refresh_enc)) = row else {
            return Ok(None);
        };
        let access_bytes = crypto::unprotect_bytes(&access_enc)?;
        let refresh_bytes = crypto::unprotect_bytes(&refresh_enc)?;
        let access_token =
            String::from_utf8(access_bytes).map_err(|_| "本地访问令牌编码无效")?;
        let refresh_token =
            String::from_utf8(refresh_bytes).map_err(|_| "本地刷新令牌编码无效")?;
        if access_token.trim().is_empty() || refresh_token.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(AccountSession {
            access_token,
            refresh_token,
            email: email.trim().to_owned(),
            auth_origin: AuthOrigin::from_storage(&origin),
        }))
    }

    pub fn clear_session(&self) -> Result<(), String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|_| "无法启动会话清理事务")?;
        tx.execute("DELETE FROM account_session WHERE id = 1", [])
            .map_err(|_| "无法清除账号会话")?;
        tx.execute("DELETE FROM account_summary_cache WHERE id = 1", [])
            .map_err(|_| "无法清除账号摘要缓存")?;
        tx.commit().map_err(|_| "无法提交会话清理事务")?;
        Ok(())
    }

    pub fn save_account_summary(&self, summary: &AccountSummary) -> Result<(), String> {
        let encoded =
            serde_json::to_string(summary).map_err(|_| "无法序列化账号摘要缓存")?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        conn.execute(
            "INSERT OR REPLACE INTO account_summary_cache (id, summary_json, fetched_at)
             VALUES (1, ?1, ?2)",
            params![encoded, unix_now_secs()],
        )
        .map_err(|_| "无法保存账号摘要缓存")?;
        Ok(())
    }

    pub fn read_account_summary(&self) -> Result<Option<AccountSummary>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT summary_json FROM account_summary_cache WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| "无法读取账号摘要缓存")?;
        match raw {
            Some(json) => Ok(serde_json::from_str::<AccountSummary>(&json).ok()),
            None => Ok(None),
        }
    }

    pub fn clear_account_summary(&self) -> Result<(), String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        conn.execute("DELETE FROM account_summary_cache WHERE id = 1", [])
            .map_err(|_| "无法清除账号摘要缓存")?;
        Ok(())
    }

    pub fn record_download_start(&self, client_id: &str) -> Result<i64, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        conn.execute(
            "INSERT INTO download_history (client_id, status, started_at)
             VALUES (?1, 'started', ?2)",
            params![client_id, unix_now_secs()],
        )
        .map_err(|_| "无法记录下载开始历史")?;
        Ok(conn.last_insert_rowid())
    }

    pub fn record_download_finish(
        &self,
        id: i64,
        version: Option<&str>,
        sha256: Option<&str>,
        status: &str,
        file_path: Option<&str>,
        error: Option<&str>,
    ) -> Result<(), String> {
        let safe_path = file_path.map(redact::redact_text);
        let safe_error = error.map(redact::redact_text);
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        conn.execute(
            "UPDATE download_history
             SET version = ?1, sha256 = ?2, status = ?3, file_path = ?4, error = ?5, finished_at = ?6
             WHERE id = ?7",
            params![
                version,
                sha256,
                status,
                safe_path,
                safe_error,
                unix_now_secs(),
                id
            ],
        )
        .map_err(|_| "无法更新下载历史")?;
        Ok(())
    }

    pub fn list_download_history(&self, limit: usize) -> Result<Vec<DownloadHistoryEntry>, String> {
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, client_id, version, sha256, status, file_path, error, started_at, finished_at
                 FROM download_history
                 ORDER BY id DESC
                 LIMIT ?1",
            )
            .map_err(|_| "无法查询下载历史")?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(DownloadHistoryEntry {
                    id: row.get(0)?,
                    client_id: row.get(1)?,
                    version: row.get(2)?,
                    sha256: row.get(3)?,
                    status: row.get(4)?,
                    file_path: row.get(5)?,
                    error: row.get(6)?,
                    started_at: row.get(7)?,
                    finished_at: row.get(8)?,
                })
            })
            .map_err(|_| "无法读取下载历史")?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(entry) = row {
                out.push(entry);
            }
        }
        Ok(out)
    }

    pub fn record_diagnostic_event(&self, event: &NewDiagnosticEvent) -> Result<(), String> {
        let now = unix_now_secs();
        let redacted_message = redact::redact_text(&event.message);
        let app_version = env!("CARGO_PKG_VERSION");
        let os_version = os_version_label();
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|_| "无法启动诊断日志写入事务")?;
        tx.execute(
            "INSERT INTO diagnostic_events
                (created_at, level, component, error_code, message, client, http_status, latency_ms, app_version, os_version)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                now,
                event.level,
                event.component,
                event.error_code,
                redacted_message,
                event.client,
                event.http_status.map(i64::from),
                event.latency_ms.map(|v| v as i64),
                app_version,
                os_version,
            ],
        )
        .map_err(|_| "无法写入诊断事件")?;
        let cutoff = now.saturating_sub(DIAGNOSTIC_EVENT_RETENTION_SECS);
        tx.execute(
            "DELETE FROM diagnostic_events
             WHERE created_at < ?1
                OR id NOT IN (SELECT id FROM diagnostic_events ORDER BY id DESC LIMIT ?2)",
            params![cutoff, MAX_DIAGNOSTIC_EVENTS],
        )
        .map_err(|_| "无法清理过期诊断事件")?;
        tx.commit().map_err(|_| "无法提交诊断事件事务")?;
        Ok(())
    }

    pub fn prune_diagnostic_events(&self) -> Result<usize, String> {
        let cutoff = unix_now_secs().saturating_sub(DIAGNOSTIC_EVENT_RETENTION_SECS);
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let deleted = conn
            .execute(
                "DELETE FROM diagnostic_events
                 WHERE created_at < ?1
                    OR id NOT IN (SELECT id FROM diagnostic_events ORDER BY id DESC LIMIT ?2)",
                params![cutoff, MAX_DIAGNOSTIC_EVENTS],
            )
            .map_err(|_| "无法清理诊断事件")?;
        Ok(deleted)
    }

    pub fn recent_diagnostic_events(&self, limit: usize) -> Result<Vec<DiagnosticEventRow>, String> {
        let _ = self.prune_diagnostic_events();
        let conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, created_at, level, component, error_code, message, client,
                        http_status, latency_ms, app_version, os_version
                 FROM diagnostic_events
                 ORDER BY id DESC
                 LIMIT ?1",
            )
            .map_err(|_| "无法查询诊断事件")?;
        let rows = stmt
            .query_map(params![limit as i64], |row| {
                Ok(DiagnosticEventRow {
                    id: row.get(0)?,
                    created_at: row.get(1)?,
                    level: row.get(2)?,
                    component: row.get(3)?,
                    error_code: row.get(4)?,
                    message: row.get(5)?,
                    client: row.get(6)?,
                    http_status: row
                        .get::<_, Option<i64>>(7)?
                        .and_then(|v| u16::try_from(v).ok()),
                    latency_ms: row
                        .get::<_, Option<i64>>(8)?
                        .and_then(|v| u64::try_from(v).ok()),
                    app_version: row.get(9)?,
                    os_version: row.get(10)?,
                })
            })
            .map_err(|_| "无法读取诊断事件")?;
        let mut out = Vec::new();
        for row in rows {
            if let Ok(item) = row {
                out.push(item);
            }
        }
        out.reverse();
        Ok(out)
    }

    /// Clears all stored diagnostic events and rotates the pseudonymous `install_id`.
    pub fn clear_diagnostic_events(&self) -> Result<usize, String> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "本地状态数据库锁不可用".to_string())?;
        let tx = conn
            .transaction()
            .map_err(|_| "无法启动诊断日志清理事务")?;
        let deleted = tx
            .execute("DELETE FROM diagnostic_events", [])
            .map_err(|_| "无法清除本地诊断事件")?;
        let next_id = generate_uuid_v4();
        tx.execute(
            "INSERT OR REPLACE INTO app_meta (key, value, updated_at) VALUES (?1, ?2, ?3)",
            params![META_INSTALL_ID, &next_id, unix_now_secs()],
        )
        .map_err(|_| "无法轮换安装标识")?;
        tx.commit().map_err(|_| "无法提交诊断日志清理事务")?;
        Ok(deleted)
    }

    /// Builds a strictly allowlisted, double-redacted diagnostic report preview matching
    /// `POST /v1/desktop/diagnostics/reports` (`schema_version = 1`, <= 5 clients, <= 100 events,
    /// <= 60 KiB).
    pub fn build_diagnostic_report_preview(
        &self,
        consent_mode: &str,
        locale: &str,
        mut client_summary: Vec<DiagnosticClientSummaryItem>,
    ) -> Result<DiagnosticReportPreview, String> {
        let mode = match consent_mode.trim() {
            "auto_opt_in" => "auto_opt_in",
            _ => "manual",
        };
        client_summary.truncate(MAX_REPORT_CLIENTS);
        let install_id = self.install_id()?;
        let rows = self.recent_diagnostic_events(MAX_REPORT_EVENTS)?;
        let mut events: Vec<DiagnosticEventItem> = rows
            .into_iter()
            .map(|row| DiagnosticEventItem {
                ts: format_unix_rfc3339(row.created_at),
                level: row.level,
                category: row.component.clone(),
                code: row.error_code,
                // Defense-in-depth: re-redact before upload serialization.
                message: redact::redact_text(&row.message),
                component: row.client.or(Some(row.component)),
                http_status: row.http_status,
                count: None,
            })
            .collect();

        let os = os_version_label();
        let arch = std::env::consts::ARCH.to_owned();
        let locale_clean = if locale.trim().is_empty() {
            "zh-CN".to_owned()
        } else {
            locale.trim().chars().take(32).collect()
        };

        loop {
            let payload = DiagnosticReportPayload {
                schema_version: 1,
                consent_mode: mode.to_owned(),
                install_id: install_id.clone(),
                app_version: env!("CARGO_PKG_VERSION").to_owned(),
                os: os.clone(),
                os_version: os.clone(),
                arch: arch.clone(),
                locale: locale_clean.clone(),
                client_summary: client_summary.clone(),
                events: events.clone(),
            };
            let json = serde_json::to_string_pretty(&payload)
                .map_err(|_| "无法序列化诊断报告预览".to_string())?;
            if json.len() <= MAX_REPORT_BYTES || events.is_empty() {
                return Ok(DiagnosticReportPreview {
                    payload_bytes: json.len(),
                    payload_json: json,
                    event_count: events.len(),
                    install_id,
                    consent_mode: mode.to_owned(),
                });
            }
            // Drop oldest events first to stay safely under the 64 KiB server body limit.
            events.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_session_save_rotate_read_clear_and_summary_cache_roundtrip() {
        let store = StateStore::open_in_memory().expect("open in-memory db");
        assert_eq!(store.read_session().unwrap(), None);
        assert_eq!(store.read_account_summary().unwrap(), None);

        let initial = AccountSession {
            access_token: "access-token-1".into(),
            refresh_token: "refresh-token-1".into(),
            email: "user@example.com".into(),
            auth_origin: AuthOrigin::Oidc,
        };
        store.save_session(&initial).expect("save initial session");
        assert_eq!(store.read_session().unwrap(), Some(initial));

        // Atomic token rotation overwrites single row (id=1).
        let rotated = AccountSession {
            access_token: "access-token-2".into(),
            refresh_token: "refresh-token-2".into(),
            email: "user@example.com".into(),
            auth_origin: AuthOrigin::Oidc,
        };
        store.save_session(&rotated).expect("rotate session");
        assert_eq!(store.read_session().unwrap(), Some(rotated));

        let mut summary = AccountSummary::basic_fallback("user@example.com");
        summary.tier = Some("std_monthly".into());
        summary.degraded = false;
        store
            .save_account_summary(&summary)
            .expect("save summary cache");
        assert_eq!(store.read_account_summary().unwrap(), Some(summary));

        // clear_session clears both session and cached summary atomically.
        store.clear_session().expect("clear session");
        assert_eq!(store.read_session().unwrap(), None);
        assert_eq!(store.read_account_summary().unwrap(), None);
    }

    #[test]
    fn diagnostic_events_redact_and_cap_ring_buffer_and_rotate_install_id() {
        let store = StateStore::open_in_memory().expect("open in-memory db");
        let id1 = store.install_id().expect("install_id");
        assert_eq!(id1.len(), 36);
        assert_eq!(store.install_id().unwrap(), id1);

        store
            .record_diagnostic_event(&NewDiagnosticEvent {
                level: "error".into(),
                component: "auth".into(),
                error_code: "AUTH_401".into(),
                message: "Token kvx_live_secret123456 failed for bob@example.com".into(),
                client: None,
                http_status: Some(401),
                latency_ms: Some(120),
            })
            .expect("record event");

        let events = store.recent_diagnostic_events(10).expect("read events");
        assert_eq!(events.len(), 1);
        assert!(!events[0].message.contains("kvx_live_secret123456"));
        assert!(!events[0].message.contains("bob@example.com"));
        assert!(events[0].message.contains("[REDACTED_KEY]"));
        assert!(events[0].message.contains("[REDACTED_EMAIL]"));

        // Clear deletes events and rotates install_id.
        let cleared = store.clear_diagnostic_events().expect("clear events");
        assert_eq!(cleared, 1);
        assert!(store.recent_diagnostic_events(10).unwrap().is_empty());
        let id2 = store.install_id().expect("rotated install_id");
        assert_ne!(id1, id2);
    }

    #[test]
    fn download_history_records_and_redacts() {
        let store = StateStore::open_in_memory().expect("open in-memory db");
        let id = store.record_download_start("codex").expect("start");
        store
            .record_download_finish(
                id,
                Some("1.2.3"),
                Some("deadbeef"),
                "failed",
                Some(r"C:\Users\Alice\AppData\Local\korvexor\downloads\codex"),
                Some("Failed with Bearer secret_token_123"),
            )
            .expect("finish");
        let history = store.list_download_history(5).expect("list");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].status, "failed");
        assert!(!history[0].file_path.as_deref().unwrap().contains("Alice"));
        assert!(
            !history[0]
                .error
                .as_deref()
                .unwrap()
                .contains("secret_token_123")
        );
    }

    #[test]
    fn diagnostic_report_preview_formats_rfc3339_and_enforces_schema() {
        assert_eq!(format_unix_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_rfc3339(1_735_539_600), "2024-12-30T06:20:00Z");

        let store = StateStore::open_in_memory().expect("open in-memory db");
        store
            .record_diagnostic_event(&NewDiagnosticEvent {
                level: "error".into(),
                component: "download".into(),
                error_code: "DL_404".into(),
                message: "Download failed for alice@example.com".into(),
                client: Some("codex".into()),
                http_status: Some(404),
                latency_ms: Some(250),
            })
            .expect("record event");

        let preview = store
            .build_diagnostic_report_preview(
                "manual",
                "zh-CN",
                vec![DiagnosticClientSummaryItem {
                    client_id: "codex".into(),
                    installed: true,
                    managed: true,
                    status: Some("ok".into()),
                    version: Some("1.0.0".into()),
                }],
            )
            .expect("preview");
        assert_eq!(preview.event_count, 1);
        assert_eq!(preview.payload_bytes, preview.payload_json.len());
        assert!(!preview.payload_json.contains("alice@example.com"));
        let parsed: DiagnosticReportPayload =
            serde_json::from_str(&preview.payload_json).expect("valid report JSON");
        assert_eq!(parsed.schema_version, 1);
        assert_eq!(parsed.consent_mode, "manual");
        assert_eq!(parsed.client_summary.len(), 1);
        assert_eq!(parsed.events.len(), 1);
        assert!(parsed.events[0].ts.ends_with('Z'));
    }
}
