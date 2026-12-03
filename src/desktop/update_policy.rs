#[cfg(test)]
mod tests {
    use super::{artifact_matches, is_manifest, platform_artifact};
    use url::Url;

    #[test]
    fn manifest_is_a_fixed_https_route() {
        let manifest = "https://gateway.example/v1/desktop-updates/latest.json";
        assert!(is_manifest(&Url::parse(manifest).unwrap()));
        for invalid in [
            "http://gateway.example/v1/desktop-updates/latest.json",
            "https://user:password@gateway.example/v1/desktop-updates/latest.json",
            "https://gateway.example/v1/desktop-updates/latest.json?channel=other",
            "https://gateway.example/v1/desktop-updates/latest.json#anchor",
        ] {
            assert!(!is_manifest(&Url::parse(invalid).unwrap()));
        }
    }

    #[test]
    fn artifact_is_bound_to_channel_platform_and_version() {
        let manifest =
            Url::parse("https://gateway.example/v1/desktop-updates/latest.json").unwrap();
        let filename = platform_artifact("windows", "x86_64").unwrap();
        let valid = "https://gateway.example/v1/desktop-updates/artifacts/0.1.5/korvexor-gateway-desktop-0.1.5-windows-x64.msi";
        assert!(artifact_matches(
            &manifest,
            &Url::parse(valid).unwrap(),
            "0.1.5",
            filename
        ));
        for url in [
            valid.replace("gateway.example", "cdn.example"),
            valid.replace("gateway.example", "gateway.example:8443"),
            valid.replace("0.1.5", "0.1.4"),
            valid.replace("windows-x64.msi", "macos-arm64.app.tar.gz"),
            format!("{valid}?token=secret"),
        ] {
            assert!(!artifact_matches(
                &manifest,
                &Url::parse(&url).unwrap(),
                "0.1.5",
                filename
            ));
        }
        assert_eq!(platform_artifact("windows", "aarch64"), None);
    }

    #[cfg(windows)]
    #[test]
    fn windows_msi_registration_accepts_the_running_executable() {
        let temporary = tempfile::tempdir().unwrap();
        let directory = temporary.path().join("Korvexor Gateway");
        std::fs::create_dir(&directory).unwrap();
        let executable = directory.join("korvexor-gateway-desktop.exe");
        std::fs::write(&executable, []).unwrap();

        assert!(super::matches_registered_msi(&executable, &directory));
        assert!(super::matches_registered_msi(
            &executable,
            &directory.canonicalize().unwrap(),
        ));
        assert!(!super::matches_registered_msi(
            &executable,
            temporary.path()
        ));
    }
}

use url::Url;

#[cfg(windows)]
pub(super) fn matches_registered_msi(
    executable: &std::path::Path,
    registered: &std::path::Path,
) -> bool {
    let (Ok(executable), Ok(registered)) = (executable.canonicalize(), registered.canonicalize())
    else {
        return false;
    };
    executable.parent() == Some(registered.as_path())
}

pub(super) fn is_manifest(url: &Url) -> bool {
    is_https_resource(url) && url.path() == "/v1/desktop-updates/latest.json"
}

pub(super) fn platform_artifact(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("windows", "x86_64") => Some("windows-x64.msi"),
        ("macos", "aarch64") => Some("macos-arm64.app.tar.gz"),
        ("macos", "x86_64") => Some("macos-x86_64.app.tar.gz"),
        _ => None,
    }
}

pub(super) fn artifact_matches(manifest: &Url, url: &Url, version: &str, platform: &str) -> bool {
    is_https_resource(url)
        && url.origin() == manifest.origin()
        && url.path()
            == format!(
                "/v1/desktop-updates/artifacts/{version}/korvexor-gateway-desktop-{version}-{platform}"
            )
}

fn is_https_resource(url: &Url) -> bool {
    url.scheme() == "https"
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
}
