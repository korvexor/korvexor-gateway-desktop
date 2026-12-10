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

    #[test]
    fn validates_resumed_update_range_and_size_bounds() {
        use super::{UpdateRangePlan, validate_update_response};

        assert_eq!(
            validate_update_response(200, 0, None, None, Some(100), 1024),
            Ok(UpdateRangePlan::Append { total: Some(100) })
        );
        assert_eq!(
            validate_update_response(206, 40, Some(100), Some("bytes 40-99/100"), Some(60), 1024),
            Ok(UpdateRangePlan::Append { total: Some(100) })
        );
        assert_eq!(
            validate_update_response(200, 40, Some(100), None, Some(100), 1024),
            Ok(UpdateRangePlan::RestartFromZero { total: Some(100) })
        );
        assert!(
            validate_update_response(206, 40, Some(100), Some("bytes 41-99/100"), Some(59), 1024)
                .is_err()
        );
        assert!(
            validate_update_response(206, 40, Some(100), Some("bytes 40-99/101"), Some(60), 1024)
                .is_err()
        );
        assert!(validate_update_response(200, 0, None, None, Some(2048), 1024).is_err());
        assert!(validate_update_response(404, 0, None, None, Some(10), 1024).is_err());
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

#[derive(Debug, PartialEq, Eq)]
pub(super) enum UpdateRangePlan {
    Append { total: Option<u64> },
    RestartFromZero { total: Option<u64> },
}

pub(super) fn validate_update_response(
    status: u16,
    offset: u64,
    expected_total: Option<u64>,
    content_range: Option<&str>,
    content_length: Option<u64>,
    max_bytes: u64,
) -> Result<UpdateRangePlan, String> {
    if offset == 0 {
        if status != 200 {
            return Err("更新服务未返回完整的安装包".into());
        }
        if content_length.is_some_and(|length| length == 0 || length > max_bytes) {
            return Err("更新包长度超出安全上限".into());
        }
        return Ok(UpdateRangePlan::Append {
            total: content_length,
        });
    }
    if status == 200 {
        if content_length.is_some_and(|length| length == 0 || length > max_bytes) {
            return Err("更新包长度超出安全上限".into());
        }
        return Ok(UpdateRangePlan::RestartFromZero {
            total: content_length,
        });
    }
    if status != 206 {
        return Err("更新断点续传响应状态无效".into());
    }
    let range = content_range.ok_or("更新断点续传缺少范围信息")?;
    let (span, total_str) = range
        .strip_prefix("bytes ")
        .and_then(|value| value.split_once('/'))
        .ok_or("更新断点续传范围格式无效")?;
    let (start_str, end_str) = span.split_once('-').ok_or("更新断点续传范围格式无效")?;
    let start: u64 = start_str.parse().map_err(|_| "更新断点续传范围格式无效")?;
    let end: u64 = end_str.parse().map_err(|_| "更新断点续传范围格式无效")?;
    let total: u64 = total_str.parse().map_err(|_| "更新断点续传范围格式无效")?;
    if total == 0
        || total > max_bytes
        || start != offset
        || end + 1 != total
        || expected_total.is_some_and(|known| known != total)
    {
        return Err("更新断点续传返回的范围与当前文件不一致".into());
    }
    let remaining = total - offset;
    if content_length.is_some_and(|length| length != remaining) {
        return Err("更新断点续传长度与范围不匹配".into());
    }
    Ok(UpdateRangePlan::Append { total: Some(total) })
}
