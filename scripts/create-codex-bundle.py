"""Create the two-file, uncompressed transport bundle; never execute its contents."""
import shutil
import stat
import sys
import zipfile
from pathlib import Path


def create(source: Path, destination: Path) -> None:
    files = [('application.msix', 1024 ** 3), ('license.xml', 1024 ** 2)]
    for name, limit in files:
        metadata = (source / name).lstat()
        if not stat.S_ISREG(metadata.st_mode) or not 0 < metadata.st_size <= limit:
            raise ValueError('Invalid official package or license file')
    with zipfile.ZipFile(destination, 'x', compression=zipfile.ZIP_STORED) as bundle:
        for name, _ in files:
            entry = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.compress_type = zipfile.ZIP_STORED
            entry.external_attr = (stat.S_IFREG | 0o600) << 16
            with (source / name).open('rb') as file, bundle.open(entry, 'w', force_zip64=True) as output:
                shutil.copyfileobj(file, output, length=1024 * 1024)
    with zipfile.ZipFile(destination) as bundle:
        if bundle.namelist() != [name for name, _ in files] or bundle.testzip() is not None:
            raise ValueError('Bundle verification failed')


if __name__ == '__main__':
    if len(sys.argv) != 3:
        raise SystemExit('Usage: create-codex-bundle.py SOURCE_DIRECTORY DESTINATION_ZIP')
    create(Path(sys.argv[1]), Path(sys.argv[2]))
