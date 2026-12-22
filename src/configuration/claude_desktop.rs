use crate::gateway::CLAUDE_AUTO_MODEL;
use std::collections::BTreeMap;
use std::path::Path;

pub fn claude_profile(root: &str, helper: &Path) -> String {
    claude_profile_settings(root, helper).to_string()
}

pub(crate) fn claude_profile_settings(root: &str, helper: &Path) -> serde_json::Value {
    serde_json::json!({
        "inferenceProvider": "gateway",
        "inferenceCredentialKind": "helper-script",
        "inferenceGatewayBaseUrl": root.trim_end_matches('/'),
        "inferenceGatewayAuthScheme": "bearer",
        "inferenceCredentialHelper": helper,
        "inferenceCredentialHelperArgs": ["--credential", "claude"],
        "inferenceCustomHeaders": {"X-Korvexor-Protocol": "anthropic"},
        "inferenceModels": [{"name": CLAUDE_AUTO_MODEL, "labelOverride": "Auto"}]
    })
}

pub fn claude_policy_values(root: &str, helper: &Path) -> BTreeMap<String, String> {
    let profile: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&claude_profile(root, helper))
            .expect("generated profile is an object");
    let mut values = profile
        .into_iter()
        .map(|(name, value)| {
            let setting = value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string());
            (name, setting)
        })
        .collect::<BTreeMap<_, _>>();
    values.insert("deploymentMode".into(), "3p".into());
    values
}
