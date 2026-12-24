use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub const APP_IDENTIFIER: &str = "com.korvexor.gateway-desktop";

pub fn resolve_windows_app_data_dir(roaming_app_data: &Path) -> PathBuf {
    roaming_app_data.join(APP_IDENTIFIER)
}

pub fn resolve_windows_local_app_data_dir(local_app_data: &Path) -> PathBuf {
    local_app_data.join(APP_IDENTIFIER)
}

pub fn resolve_macos_app_data_dir(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join(APP_IDENTIFIER)
}

fn parse_absolute_path(value: &OsStr) -> Option<PathBuf> {
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(value);
    path.is_absolute().then_some(path)
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).and_then(|value| parse_absolute_path(&value))
}

pub fn home_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        #[cfg(feature = "desktop")]
        if let Some(dir) = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(dir);
        }
        if let Some(dir) = env_path("USERPROFILE") {
            return Ok(dir);
        }
        Err("无法定位用户主目录".into())
    }

    #[cfg(not(windows))]
    {
        if let Some(dir) = env_path("HOME") {
            return Ok(dir);
        }
        #[cfg(feature = "desktop")]
        if let Some(dir) = directories::UserDirs::new()
            .map(|dirs| dirs.home_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(dir);
        }
        Err("无法定位用户主目录".into())
    }
}

pub fn app_data_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        #[cfg(feature = "desktop")]
        if let Some(roaming) = directories::BaseDirs::new()
            .map(|dirs| dirs.data_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(resolve_windows_app_data_dir(&roaming));
        }
        if let Some(roaming) = env_path("APPDATA") {
            return Ok(resolve_windows_app_data_dir(&roaming));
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
        if let Some(dirs) = directories::BaseDirs::new()
            && dirs.data_dir().is_absolute()
        {
            return Ok(dirs.data_dir().join(APP_IDENTIFIER));
        }
        Ok(home_dir()?.join(".local").join("share").join(APP_IDENTIFIER))
    }
}

pub fn app_local_data_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        #[cfg(feature = "desktop")]
        if let Some(local) = directories::BaseDirs::new()
            .map(|dirs| dirs.data_local_dir().to_path_buf())
            .filter(|dir| dir.is_absolute())
        {
            return Ok(resolve_windows_local_app_data_dir(&local));
        }
        if let Some(local) = env_path("LOCALAPPDATA") {
            return Ok(resolve_windows_local_app_data_dir(&local));
        }
        Err("无法定位应用本地数据目录".into())
    }

    #[cfg(not(windows))]
    {
        app_data_dir()
    }
}

pub fn updates_staging_dir() -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    {
        Ok(home_dir()?
            .join("Library")
            .join("Caches")
            .join(APP_IDENTIFIER)
            .join("updates"))
    }

    #[cfg(not(target_os = "macos"))]
    {
        Ok(app_local_data_dir()?.join("updates"))
    }
}

pub fn download_dir() -> Result<PathBuf, String> {
    #[cfg(feature = "desktop")]
    if let Some(dir) = directories::UserDirs::new()
        .and_then(|dirs| dirs.download_dir().map(Path::to_path_buf))
        .filter(|dir| dir.is_absolute())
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
    fn windows_app_data_dirs_split_roaming_and_local() {
        let roaming = Path::new(r"C:\Users\Alice\AppData\Roaming");
        let local = Path::new(r"C:\Users\Alice\AppData\Local");
        assert_eq!(
            resolve_windows_app_data_dir(roaming),
            roaming.join("com.korvexor.gateway-desktop")
        );
        assert_eq!(
            resolve_windows_local_app_data_dir(local),
            local.join("com.korvexor.gateway-desktop")
        );
        assert_ne!(
            resolve_windows_app_data_dir(roaming),
            resolve_windows_local_app_data_dir(local)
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
    fn parse_absolute_path_rejects_empty_and_relative_paths() {
        assert_eq!(parse_absolute_path(OsStr::new("")), None);
        assert_eq!(parse_absolute_path(OsStr::new("relative/dir")), None);
        assert_eq!(parse_absolute_path(OsStr::new(".")), None);

        #[cfg(windows)]
        let absolute = OsStr::new(r"C:\Users\Alice\AppData\Roaming");
        #[cfg(not(windows))]
        let absolute = OsStr::new("/Users/alice");
        assert_eq!(parse_absolute_path(absolute), Some(PathBuf::from(absolute)));
    }

    #[test]
    fn runtime_dirs_resolve_expected_app_data_and_downloads() {
        let home = home_dir().expect("home_dir should resolve");
        assert!(home.is_absolute());

        let app_data = app_data_dir().expect("app_data_dir should resolve");
        let app_local = app_local_data_dir().expect("app_local_data_dir should resolve");
        assert!(app_data.is_absolute());
        assert!(app_local.is_absolute());
        assert_eq!(
            app_data.file_name().and_then(|name| name.to_str()),
            Some(APP_IDENTIFIER)
        );
        assert_eq!(
            app_local.file_name().and_then(|name| name.to_str()),
            Some(APP_IDENTIFIER)
        );

        #[cfg(windows)]
        assert_ne!(
            app_data, app_local,
            "Windows Roaming app_data_dir and Local app_local_data_dir must differ"
        );
        #[cfg(not(windows))]
        assert_eq!(app_data, app_local);

        let downloads = download_dir().expect("download_dir should resolve");
        assert!(downloads.is_absolute());
    }
}
