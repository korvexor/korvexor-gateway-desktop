use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-env-changed=KORVEXOR_UPDATE_ENDPOINT");
    println!("cargo::rerun-if-env-changed=KORVEXOR_UPDATE_PUBKEY");
    println!("cargo::rerun-if-env-changed=TAURI_CONFIG");

    let (endpoint, pubkey) = resolve_update_channel();
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR must be set"));
    let generated = format!(
        "pub const UPDATE_ENDPOINT: &str = {endpoint:?};\npub const UPDATE_PUBKEY: &str = {pubkey:?};\n"
    );
    fs::write(out_dir.join("update_channel.rs"), generated)
        .expect("failed to write update_channel.rs");

    #[cfg(windows)]
    if env::var_os("CARGO_CFG_WINDOWS").is_some() && env::var_os("CARGO_FEATURE_DESKTOP").is_some()
    {
        println!("cargo::rerun-if-changed=icons/gateway-logo.ico");
        let mut resource = winresource::WindowsResource::new();
        resource
            .set_icon("icons/gateway-logo.ico")
            .set("ProductName", "Korvexor Gateway")
            .set("FileDescription", "Korvexor Gateway Desktop")
            .set("CompanyName", "Korvexor");
        resource
            .compile_for("korvexor-gateway-desktop")
            .expect("failed to compile Windows resources");
    }
}

fn non_blank_env(name: &str) -> Option<String> {
    let value = env::var(name).ok()?;
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn resolve_update_channel() -> (String, String) {
    match (
        non_blank_env("KORVEXOR_UPDATE_ENDPOINT"),
        non_blank_env("KORVEXOR_UPDATE_PUBKEY"),
    ) {
        (Some(endpoint), Some(pubkey)) => return (endpoint, pubkey),
        (Some(_), None) | (None, Some(_)) => return (String::new(), String::new()),
        (None, None) => {}
    }

    if let Some(config) = non_blank_env("TAURI_CONFIG")
        && let Some(channel) = parse_tauri_config(&config)
    {
        return channel;
    }

    (String::new(), String::new())
}

fn parse_tauri_config(raw: &str) -> Option<(String, String)> {
    let root: serde_json::Value = serde_json::from_str(raw).ok()?;
    let updater = root.pointer("/plugins/updater")?;
    let require_signed = match updater.get("requireSignedVersion") {
        None => true,
        Some(value) => value.as_bool()?,
    };
    if !require_signed {
        return None;
    }
    for forbidden in [
        "allowDowngrades",
        "dangerousInsecureTransportProtocol",
        "dangerousAcceptInvalidCerts",
        "dangerousAcceptInvalidHostnames",
    ] {
        if let Some(value) = updater.get(forbidden)
            && value.as_bool() != Some(false)
        {
            return None;
        }
    }
    let pubkey = updater.get("pubkey")?.as_str()?.trim();
    if pubkey.is_empty() {
        return None;
    }
    let endpoints = updater.get("endpoints")?.as_array()?;
    let [endpoint] = endpoints.as_slice() else {
        return None;
    };
    let endpoint = endpoint.as_str()?.trim();
    if endpoint.is_empty() {
        return None;
    }
    Some((endpoint.to_owned(), pubkey.to_owned()))
}
