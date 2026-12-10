use std::fs::OpenOptions;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

/// Only the fixed, uncompressed vendor package and offline license are admitted.
/// Callers supply a new private temporary directory, never a user installation path.
pub fn extract_codex_bundle(
    reader: impl Read + Seek,
    directory: &Path,
) -> Result<(PathBuf, PathBuf), String> {
    let mut archive = zip::ZipArchive::new(reader).map_err(|_| "Codex 离线安装包格式无效")?;
    if archive.len() != 2 {
        return Err("Codex 离线包必须包含应用和许可证两个文件".into());
    }
    let files = [
        ("application.msix", super::MAX_INSTALLER_BYTES),
        ("license.xml", 1024 * 1024),
    ];
    // Validate the entire inventory before creating any output.
    for (name, limit) in files {
        let file = archive
            .by_name(name)
            .map_err(|_| "Codex 离线包缺少应用或许可证")?;
        if file.encrypted()
            || !file.is_file()
            || file.size() == 0
            || file.size() > limit
            || file.compression() != zip::CompressionMethod::Stored
            || file
                .unix_mode()
                .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        {
            return Err("Codex 离线包文件类型或大小无效".into());
        }
    }
    for (name, limit) in files {
        let source = archive.by_name(name).map_err(|_| "无法读取 Codex 离线包")?;
        let size = source.size();
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join(name))
            .map_err(|_| "无法创建离线安装文件")?;
        let copied = std::io::copy(&mut source.take(limit + 1), &mut output)
            .map_err(|_| "Codex 离线包内容损坏")?;
        if copied != size {
            return Err("Codex 离线包长度不匹配".into());
        }
        output.sync_all().map_err(|_| "无法保存离线安装文件")?;
    }
    Ok((directory.join(files[0].0), directory.join(files[1].0)))
}
