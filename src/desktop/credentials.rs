use super::Client;

const SERVICE: &str = "com.korvexor.gateway-desktop";

fn entry(client: Client) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, client.id()).map_err(|_| "无法访问系统凭据库".into())
}

pub(super) fn read_key(client: Client) -> Result<Option<String>, String> {
    match entry(client)?.get_password() {
        Ok(key) => Ok(Some(key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法读取系统凭据库中的 Gateway Key".into()),
    }
}

pub(super) fn set_key(client: Client, key: Option<&str>) -> Result<(), String> {
    let entry = entry(client)?;
    let result = match key {
        Some(key) => entry.set_password(key),
        None => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            result => result,
        },
    };
    result.map_err(|_| "无法更新系统凭据库中的 Gateway Key".into())
}
