use super::{Client, KeySlot};

const SERVICE: &str = "com.korvexor.gateway-desktop";

#[derive(Clone, Copy)]
pub(super) enum AccountSlot {
    Access,
    Refresh,
    Email,
    AuthOrigin,
}

impl AccountSlot {
    fn account(self) -> &'static str {
        match self {
            Self::Access => "account-access",
            Self::Refresh => "account-refresh",
            Self::Email => "account-email",
            Self::AuthOrigin => "account-auth-origin",
        }
    }
}

fn entry(client: Client, slot: KeySlot) -> Result<keyring::Entry, String> {
    let account = match slot {
        KeySlot::Active => client.id(),
        KeySlot::Backup => match client {
            Client::Codex => "codex-transaction-backup",
            Client::Claude => "claude-transaction-backup",
            Client::ClaudeCode => "claude-code-transaction-backup",
            Client::Cursor => "cursor-transaction-backup",
            Client::OpenCode => "opencode-transaction-backup",
        },
    };
    keyring::Entry::new(SERVICE, account).map_err(|_| "无法访问系统凭据库".into())
}

fn account_entry(slot: AccountSlot) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, slot.account()).map_err(|_| "无法访问系统凭据库".into())
}

pub(super) fn read_key(client: Client, slot: KeySlot) -> Result<Option<String>, String> {
    match entry(client, slot)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法读取系统凭据库中的 Gateway Key".into()),
    }
}

pub(super) fn set_key(client: Client, slot: KeySlot, key: Option<&str>) -> Result<(), String> {
    let entry = entry(client, slot)?;
    let result = match key {
        Some(key) => entry.set_password(key),
        None => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            result => result,
        },
    };
    result.map_err(|_| "无法更新系统凭据库中的 Gateway Key".into())
}

pub(super) fn read_account_slot(slot: AccountSlot) -> Result<Option<String>, String> {
    match account_entry(slot)?.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法读取系统凭据库中的账号凭据".into()),
    }
}

pub(super) fn set_account_slot(slot: AccountSlot, value: Option<&str>) -> Result<(), String> {
    let entry = account_entry(slot)?;
    let result = match value {
        Some(value) => entry.set_password(value),
        None => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            result => result,
        },
    };
    result.map_err(|_| "无法更新系统凭据库中的账号凭据".into())
}
