"""Transfer complete preview installers, verify public readback, and publish release links."""

import argparse
from contextlib import contextmanager
import hashlib
from http.client import HTTPException, HTTPSConnection
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import tomllib
from urllib.parse import urlencode, urlsplit

REPOSITORY = 'korvexor/korvexor-gateway-desktop'
ROOT = Path(__file__).resolve().parents[1]
HOST = 'api.korvexor.cn'
INTAKE = '/v1/desktop-release-intake'
PUBLIC = '/v1/desktop-updates/artifacts'
AUDIENCE = 'korvexor-desktop-preview'
MAX_BYTES = 256 * 1024 * 1024
MAX_METADATA = 64 * 1024
PACKAGE_TYPES = {
    'windows-x64': 'msi',
    'macos-arm64': 'dmg',
    'macos-x86_64': 'dmg',
}
PRODUCT = 'korvexor-gateway-desktop'


class PreviewError(ValueError):
    """A release validation message suitable for public workflow logs."""


def app_version():
    config = json.loads((ROOT / 'tauri.conf.json').read_text(encoding='utf-8'))
    cargo = tomllib.loads((ROOT / 'Cargo.toml').read_text(encoding='utf-8'))
    lock = tomllib.loads((ROOT / 'Cargo.lock').read_text(encoding='utf-8'))
    versions = [entry['version'] for entry in lock['package'] if entry['name'] == PRODUCT]
    if cargo['package']['version'] != config['version'] or versions != [config['version']]:
        raise PreviewError('application, Cargo and lockfile versions disagree')
    return config['version']


def git_head():
    return subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True, timeout=10).strip()


def release_source(version):
    parts = re.fullmatch(r'(0|[1-9][0-9]{0,2})\.(0|[1-9][0-9]{0,2})\.(0|[1-9][0-9]{0,4})', version)
    if (not parts or any(int(part) > limit for part, limit in zip(parts.groups(), (255, 255, 65535)))
            or version != app_version()):
        raise PreviewError('release version must match the application and fit Windows Installer version numbers')
    if (os.environ['GITHUB_REPOSITORY'] != REPOSITORY or
            os.environ['GITHUB_REF'] != 'refs/heads/main' or
            os.environ['GITHUB_EVENT_NAME'] != 'workflow_dispatch'):
        raise PreviewError('preview release requires a manual run on the official main branch')
    sha = os.environ['GITHUB_SHA']
    if not re.fullmatch(r'[0-9a-f]{40}', sha) or sha != git_head():
        raise PreviewError('checkout differs from workflow source')
    return sha


def artifact_names(version):
    return {platform: f'{PRODUCT}-{version}-{platform}.{suffix}' for platform, suffix in PACKAGE_TYPES.items()}


@contextmanager
def request(method, path, *, host=HOST, expected=200, headers=None, body=None, timeout=60):
    connection = HTTPSConnection(host, timeout=timeout)
    try:
        connection.request(method, path, body=body, headers=headers or {})
        with connection.getresponse() as response:
            if response.status != expected:
                raise PreviewError(f'{method} {host} returned HTTP {response.status}, expected {expected}')
            yield response
    finally:
        connection.close()


def response_json(response):
    data = response.read(MAX_METADATA + 1)
    if len(data) > MAX_METADATA:
        raise PreviewError('release response exceeded the metadata limit')
    return json.loads(data)


def auth_headers():
    url = urlsplit(os.environ['ACTIONS_ID_TOKEN_REQUEST_URL'])
    if (url.scheme != 'https' or not url.hostname or not url.hostname.endswith('.actions.githubusercontent.com')
            or url.username or url.password or url.port or url.fragment):
        raise PreviewError('unexpected GitHub identity endpoint')
    query = f'{url.query}&' if url.query else ''
    path = f'{url.path}?{query}{urlencode({"audience": AUDIENCE})}'
    auth = {'Authorization': f"Bearer {os.environ['ACTIONS_ID_TOKEN_REQUEST_TOKEN']}"}
    # Do not emit identity server bodies or bearer credentials to workflow logs.
    with request('GET', path, host=url.hostname, headers=auth) as response:
        value = response_json(response)['value']
    if not isinstance(value, str) or not re.fullmatch(r'[A-Za-z0-9_.-]+', value):
        raise PreviewError('GitHub returned an invalid identity token')
    return {'Authorization': f'Bearer {value}'}


def check_intake():
    with request('GET', f'{INTAKE}/auth-check', expected=204, headers=auth_headers()):
        print('Release intake accepted the workflow identity')


def upload(version, platform, source):
    filename = artifact_names(version)[platform]
    if source.suffix != f'.{PACKAGE_TYPES[platform]}' or not source.is_file():
        raise PreviewError('installer type does not match the release platform')
    with source.open('rb') as contents:
        length = os.fstat(contents.fileno()).st_size
        if not 0 < length <= MAX_BYTES:
            raise PreviewError('installer size falls outside the release limit')
        digest = hashlib.file_digest(contents, 'sha256').hexdigest()
        contents.seek(0)
        headers = {
            **auth_headers(), 'Content-Length': str(length), 'Content-Type': 'application/octet-stream',
            'X-Desktop-SHA256': digest,
        }
        with request('PUT', f'{INTAKE}/{version}/{filename}', expected=204, headers=headers, body=contents):
            print(f'Verified intake of {filename} ({length} bytes, SHA-256 {digest})')


def verify_receipt(receipt, version, sha):
    if (not isinstance(receipt, dict) or receipt.get('mode') != 'manual_preview'
            or receipt.get('version') != version or receipt.get('sourceSha') != sha):
        raise PreviewError('published receipt does not match the requested preview source')
    digests = receipt.get('sha256')
    if (not isinstance(digests, dict) or set(digests) != set(artifact_names(version).values())
            or any(not isinstance(digest, str) or not re.fullmatch('[0-9a-f]{64}', digest) for digest in digests.values())):
        raise PreviewError('published receipt needs the three full installers and their SHA-256 digests')
    return digests


def verify_public_file(version, filename, expected_digest):
    path = f'{PUBLIC}/{version}/{filename}'
    digest = hashlib.sha256()
    total = 0
    with request('GET', path, headers={'Accept-Encoding': 'identity'}) as response:
        while chunk := response.read(1024 * 1024):
            total += len(chunk)
            if total > MAX_BYTES:
                raise PreviewError(f'public download exceeds the limit for {filename}')
            digest.update(chunk)
    if not total or digest.hexdigest() != expected_digest:
        raise PreviewError(f'public download SHA-256 differs for {filename}')
    with request('GET', f'{path}.sha256') as response:
        sidecar = response.read(512).decode('ascii').split()
    if sidecar != [expected_digest, filename]:
        raise PreviewError(f'public SHA-256 sidecar differs for {filename}')
    print(f'Public readback of {filename} verified ({total} bytes, SHA-256 {expected_digest})')


def tag_source(tag):
    ref = f'refs/tags/{tag}'
    out = subprocess.run(
        ['git', 'ls-remote', '--exit-code', f'https://github.com/{REPOSITORY}.git', ref, f'{ref}^{{}}'],
        check=False, capture_output=True, text=True, timeout=30,
    )
    if out.returncode == 2:
        return None
    if out.returncode:
        raise PreviewError('could not verify the current remote release tag')
    commits = dict((name, sha) for sha, name in (entry.split() for entry in out.stdout.splitlines()))
    return commits.get(f'{ref}^{{}}', commits.get(ref))


def release_notes(version):
    labels = ['Windows x64 MSI', 'macOS Apple Silicon DMG', 'macOS Intel DMG']
    downloads = []
    for label, filename in zip(labels, artifact_names(version).values()):
        url = f'https://{HOST}{PUBLIC}/{version}/{filename}'
        downloads.append(f'- **{label}** · [下载安装包]({url}) · [SHA-256]({url}.sha256)')
    return '\n'.join([
        f'# Korvexor Gateway Desktop v{version}', '', '## 完整安装包', '', *downloads, '',
        'Windows 预览包使用自签名证书。首次从 0.1.6 或更早的当前用户版迁移时，先恢复客户端配置并卸载旧版，再运行新版 MSI。', '',
        'macOS 14 或更新版本请使用对应架构的 DMG，并将应用拖入「应用程序」。预览包使用临时签名。', '',
        '本预览版通过完整安装包手动安装或更新。', '',
    ])


def publish_github_release(version, sha):
    tag = f'v{version}'
    existing = tag_source(tag)
    if existing is not None and existing != sha:
        raise PreviewError('GitHub tag already belongs to a different source commit')
    command = ['gh', 'release']
    fields = 'tagName,isPrerelease,isDraft,assets,body,url'
    lookup = command + ['view', tag, '--repo', REPOSITORY, '--json', fields]
    result = subprocess.run(lookup, capture_output=True, text=True, encoding='utf-8', timeout=30)
    if result.returncode:
        with TemporaryDirectory() as folder:
            notes = Path(folder) / 'notes.md'
            notes.write_text(release_notes(version), encoding='utf-8')
            subprocess.run(command + [
                'create', tag, '--repo', REPOSITORY, '--target', sha, '--prerelease', '--latest=false',
                '--title', f'Korvexor Gateway Desktop {tag}', '--notes-file', str(notes),
            ], check=True, timeout=30)
        result = subprocess.run(lookup, check=True, capture_output=True, text=True, encoding='utf-8', timeout=30)
    release = json.loads(result.stdout)
    if (tag_source(tag) != sha or release['tagName'] != tag or not release['isPrerelease']
            or release['isDraft'] or release['assets']
            or any(f'https://{HOST}{PUBLIC}/{version}/{name}.sha256' not in release['body']
                   for name in artifact_names(version).values())):
        raise PreviewError('GitHub Release did not match the verified link-only preview')
    print(release['url'])


def finalize(version, sha):
    if (existing := tag_source(f'v{version}')) is not None and existing != sha:
        raise PreviewError('GitHub tag already belongs to a different source commit')
    with request('POST', f'{INTAKE}/{version}/publish', headers=auth_headers(), body=b'', timeout=185) as response:
        receipt = response_json(response)
    for filename, digest in verify_receipt(receipt, version, sha).items():
        verify_public_file(version, filename, digest)
    publish_github_release(version, sha)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('version')
    commands = parser.add_subparsers(dest='command', required=True)
    commands.add_parser('plan')
    commands.add_parser('probe')
    send = commands.add_parser('upload')
    send.add_argument('platform', choices=PACKAGE_TYPES)
    send.add_argument('file', type=Path)
    commands.add_parser('finalize')
    args = parser.parse_args()

    sha = release_source(args.version)
    if args.command == 'plan':
        with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8') as output:
            output.write(f'version={args.version}\n')
        print(f'Preview version {args.version} pinned to {sha}')
    elif args.command == 'probe':
        check_intake()
    elif args.command == 'upload':
        upload(args.version, args.platform, args.file)
    else:
        finalize(args.version, sha)


if __name__ == '__main__':
    try:
        main()
    except PreviewError as error:
        sys.exit(f'Desktop preview release failed: {error}')
    except (HTTPException, KeyError, OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f'Desktop preview release failed ({type(error).__name__})')
