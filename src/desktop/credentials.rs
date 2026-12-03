use super::{Client, KeySlot};

const SERVICE: &str = "com.korvexor.gateway-desktop";

fn entry(client: Client, slot: KeySlot) -> Result<keyring::Entry, String> {
    let account = match slot {
        KeySlot::Active => client.id(),
        KeySlot::Backup => match client {
            Client::Codex => "codex-transaction-backup",
            Client::Claude => "claude-transaction-backup",
        },
    };
    keyring::Entry::new(SERVICE, account).map_err(|_| "无法访问系统凭据库".into())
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
