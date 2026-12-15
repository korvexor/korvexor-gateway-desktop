use std::path::{Path, PathBuf};

pub const APP_IDENTIFIER: &str = "com.korvexor.gateway-desktop";

pub fn resolve_windows_app_data_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join(APP_IDENTIFIER)
}

pub fn resolve_macos_app_data_dir(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_IDENTIFIER)
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub fn home_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let env_home = env_path("USERPROFILE");
    #[cfg(not(windows))]
    let env_home = env_path("HOME");

    if let Some(dir) = env_home {
        return Ok(dir);
    }

    #[cfg(feature = "desktop")]
    if let Some(dirs) = directories::UserDirs::new() {
        return Ok(dirs.home_dir().to_path_buf());
    }

    Err("无法定位用户主目录".into())
}

pub fn app_data_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        if let Some(local_app_data) = env_path("LOCALAPPDATA") {
            return Ok(resolve_windows_app_data_dir(&local_app_data));
        }
        #[cfg(feature = "desktop")]
        if let Some(dirs) = directories::BaseDirs::new() {
            return Ok(resolve_windows_app_data_dir(dirs.data_local_dir()));
        }
        Err("无法定位应用数据目录".into())
    }

    #[cfg(target_os = "macos")]
    {
        Ok(resolve_macos_app_data_dir(&home_dir()?))
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if let Some(xdg) = env_path("XDG_DATA_HOME") {
            return Ok(xdg.join(APP_IDENTIFIER));
        }
        #[cfg(feature = "desktop")]
        if let Some(dirs) = directories::BaseDirs::new() {
            return Ok(dirs.data_local_dir().join(APP_IDENTIFIER));
        }
        Ok(home_dir()?.join(".local").join("share").join(APP_IDENTIFIER))
    }
}

pub fn app_local_data_dir() -> Result<PathBuf, String> {
    app_data_dir()
}

pub fn download_dir() -> Result<PathBuf, String> {
    #[cfg(feature = "desktop")]
    if let Some(dir) = directories::UserDirs::new()
        .and_then(|dirs| dirs.download_dir().map(Path::to_path_buf))
    {
        return Ok(dir);
    }

    home_dir()
        .map(|home| home.join("Downloads"))
        .map_err(|_| "无法定位系统下载文件夹".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_app_data_dir_matches_identifier() {
        let base = Path::new(r"C:\Users\Alice\AppData\Local");
        assert_eq!(
            resolve_windows_app_data_dir(base),
            base.join("com.korvexor.gateway-desktop")
        );
    }

    #[test]
    fn macos_app_data_dir_matches_identifier() {
        let home = Path::new("/Users/alice");
        assert_eq!(
            resolve_macos_app_data_dir(home),
            home.join("Library")
                .join("Application Support")
                .join("com.korvexor.gateway-desktop")
        );
    }

    #[test]
    fn runtime_dirs_resolve_consistent_app_data_and_downloads() {
        let home = home_dir().expect("home_dir should resolve");
        assert!(!home.as_os_str().is_empty());

        let app_data = app_data_dir().expect("app_data_dir should resolve");
        let app_local = app_local_data_dir().expect("app_local_data_dir should resolve");
        assert_eq!(app_data, app_local);
        assert_eq!(
            app_data.file_name().and_then(|name| name.to_str()),
            Some(APP_IDENTIFIER)
        );

        let downloads = download_dir().expect("download_dir should resolve");
        assert!(!downloads.as_os_str().is_empty());
    }
}
