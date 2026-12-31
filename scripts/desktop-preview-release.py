"""Transfer complete preview installers, verify public readback, and publish release links."""

import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import hmac
from http.client import HTTPException, HTTPSConnection
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import tomllib
from urllib.parse import quote, urlencode, urlsplit

REPOSITORY = 'korvexor/korvexor-gateway-desktop'
ROOT = Path(__file__).resolve().parents[1]
HOST = 'api.korvexor.cn'
INTAKE = '/v1/desktop-release-intake'
PUBLIC = '/v1/desktop-updates/artifacts'
DEFAULT_R2_BUCKET = 'korvexor-downloads'
DEFAULT_R2_PUBLIC_HOST = 'dl.korvexor.com'
R2_CACHE_CONTROL = 'public, max-age=2592000, immutable'
R2_MANIFEST_KEY = 'v1/desktop-updates/latest.json'
R2_MANIFEST_CACHE_CONTROL = 'public, max-age=60, must-revalidate'
EMPTY_SHA256 = hashlib.sha256(b'').hexdigest()
AUDIENCE = 'korvexor-desktop-preview'
MAX_BYTES = 256 * 1024 * 1024
MAX_METADATA = 64 * 1024
PACKAGE_TYPES = {
    'windows-x64': 'msi',
    'macos-arm64': 'dmg',
    'macos-x86_64': 'dmg',
}
PLATFORM_LABELS = {
    'windows-x64': 'Windows x64 MSI',
    'macos-arm64': 'macOS Apple Silicon DMG',
    'macos-x86_64': 'macOS Intel DMG',
}
PLATFORM_SELECTIONS = {
    'all': ('windows-x64', 'macos-arm64', 'macos-x86_64'),
    'windows-only': ('windows-x64',),
    'macos-only': ('macos-arm64', 'macos-x86_64'),
    'macos-arm64-only': ('macos-arm64',),
    'macos-x86_64-only': ('macos-x86_64',),
}
MACOS_MATRIX_ENTRIES = {
    'macos-arm64': {
        'runner': 'macos-15',
        'target': 'aarch64-apple-darwin',
        'arch': 'arm64',
    },
    'macos-x86_64': {
        'runner': 'macos-15-intel',
        'target': 'x86_64-apple-darwin',
        'arch': 'x86_64',
    },
}
UPDATER_PACKAGES = {
    'windows-x64': ('windows-x86_64', 'msi'),
    'macos-arm64': ('darwin-aarch64', 'app.tar.gz'),
    'macos-x86_64': ('darwin-x86_64', 'app.tar.gz'),
}
MANIFEST_KEY_TO_PLATFORM = {
    manifest_key: platform for platform, (manifest_key, _) in UPDATER_PACKAGES.items()
}
STAGE_TYPES = {
    'windows-x64': ('windows-x64', 'msi'),
    'macos-arm64': ('macos-arm64', 'dmg'),
    'macos-x86_64': ('macos-x86_64', 'dmg'),
    'macos-arm64-updater': ('macos-arm64', 'app.tar.gz'),
    'macos-x86_64-updater': ('macos-x86_64', 'app.tar.gz'),
}
PRODUCT = 'korvexor-gateway-desktop'


class PreviewError(ValueError):
    """A release validation message suitable for public workflow logs."""


class PreviewHTTPError(PreviewError):
    """An unexpected HTTP status returned by a release endpoint."""

    def __init__(self, method, host, status, expected):
        self.status = status
        super().__init__(f'{method} {host} returned HTTP {status}, expected {expected}')


def app_version():
    cargo = tomllib.loads((ROOT / 'Cargo.toml').read_text(encoding='utf-8'))
    lock = tomllib.loads((ROOT / 'Cargo.lock').read_text(encoding='utf-8'))
    version = cargo['package']['version']
    versions = [entry['version'] for entry in lock['package'] if entry['name'] == PRODUCT]
    if versions != [version]:
        raise PreviewError('Cargo and lockfile versions disagree')
    return version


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


def selected_platforms(platforms='all'):
    if platforms not in PLATFORM_SELECTIONS:
        raise PreviewError(f'unsupported platforms selection: {platforms}')
    return PLATFORM_SELECTIONS[platforms]


def macos_matrix_for_platforms(platforms='all'):
    return [MACOS_MATRIX_ENTRIES[p] for p in selected_platforms(platforms) if p in MACOS_MATRIX_ENTRIES]


def artifact_names(version, platforms='all'):
    return {
        platform: f'{PRODUCT}-{version}-{platform}.{PACKAGE_TYPES[platform]}'
        for platform in selected_platforms(platforms)
    }


def updater_artifact_names(version, platforms='all'):
    return {
        platform: (
            UPDATER_PACKAGES[platform][0],
            f'{PRODUCT}-{version}-{platform}.{UPDATER_PACKAGES[platform][1]}',
        )
        for platform in selected_platforms(platforms)
    }


def stage_filename(version, stage_kind):
    platform, suffix = STAGE_TYPES[stage_kind]
    return f'{PRODUCT}-{version}-{platform}.{suffix}', suffix


@contextmanager
def request(method, path, *, host=HOST, expected=200, headers=None, body=None, timeout=60):
    connection = HTTPSConnection(host, timeout=timeout)
    try:
        connection.request(method, path, body=body, headers=headers or {})
        with connection.getresponse() as response:
            if response.status != expected:
                raise PreviewHTTPError(method, host, response.status, expected)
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


def r2_config(*, required=False):
    account_id = os.environ.get('R2_ACCOUNT_ID', '').strip()
    access_key_id = os.environ.get('R2_ACCESS_KEY_ID', '').strip()
    secret_access_key = os.environ.get('R2_SECRET_ACCESS_KEY', '').strip()
    provided = [bool(account_id), bool(access_key_id), bool(secret_access_key)]
    if not any(provided):
        if required:
            raise PreviewError(
                'missing R2 configuration: R2_ACCOUNT_ID, R2_ACCESS_KEY_ID, and R2_SECRET_ACCESS_KEY must be set'
            )
        return None
    if not all(provided):
        raise PreviewError(
            'incomplete R2 configuration: R2_ACCOUNT_ID, R2_ACCESS_KEY_ID, and R2_SECRET_ACCESS_KEY must all be set'
        )
    if not re.fullmatch(r'[0-9a-f]{32}', account_id):
        raise PreviewError('invalid R2_ACCOUNT_ID')
    bucket = os.environ.get('R2_BUCKET', '').strip() or DEFAULT_R2_BUCKET
    if not re.fullmatch(r'[a-z0-9][a-z0-9-]{1,61}[a-z0-9]', bucket):
        raise PreviewError('invalid R2_BUCKET')
    public_host = os.environ.get('R2_PUBLIC_HOST', '').strip() or DEFAULT_R2_PUBLIC_HOST
    if not re.fullmatch(r'[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)+', public_host):
        raise PreviewError('invalid R2_PUBLIC_HOST')
    return {
        'account_id': account_id,
        'access_key_id': access_key_id,
        'secret_access_key': secret_access_key,
        'bucket': bucket,
        'endpoint_host': f'{account_id}.r2.cloudflarestorage.com',
        'public_host': public_host,
    }


def _hmac_sha256(key, message):
    return hmac.new(key, message.encode('utf-8'), hashlib.sha256).digest()


def r2_signed_headers(method, path, payload_sha256, config, extra_headers=None, *, now=None):
    moment = now or datetime.now(timezone.utc)
    amz_date = moment.strftime('%Y%m%dT%H%M%SZ')
    date_stamp = moment.strftime('%Y%m%d')
    headers = {
        'Host': config['endpoint_host'],
        'x-amz-content-sha256': payload_sha256,
        'x-amz-date': amz_date,
    }
    if extra_headers:
        headers.update(extra_headers)
    canonical_pairs = sorted((key.lower(), ' '.join(str(value).strip().split())) for key, value in headers.items())
    signed_headers = ';'.join(key for key, _ in canonical_pairs)
    canonical_headers = ''.join(f'{key}:{value}\n' for key, value in canonical_pairs)
    canonical_uri = quote(path, safe='/-_.~')
    canonical_request = f'{method.upper()}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_sha256}'
    scope = f'{date_stamp}/auto/s3/aws4_request'
    string_to_sign = (
        f'AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n'
        f'{hashlib.sha256(canonical_request.encode("utf-8")).hexdigest()}'
    )
    signing_key = _hmac_sha256(
        _hmac_sha256(
            _hmac_sha256(_hmac_sha256(('AWS4' + config['secret_access_key']).encode('utf-8'), date_stamp), 'auto'),
            's3',
        ),
        'aws4_request',
    )
    signature = hmac.new(signing_key, string_to_sign.encode('utf-8'), hashlib.sha256).hexdigest()
    headers['Authorization'] = (
        f"AWS4-HMAC-SHA256 Credential={config['access_key_id']}/{scope}, "
        f'SignedHeaders={signed_headers}, Signature={signature}'
    )
    return headers


def check_r2(config):
    path = f"/{config['bucket']}"
    headers = r2_signed_headers('HEAD', path, EMPTY_SHA256, config)
    with request('HEAD', path, host=config['endpoint_host'], expected=200, headers=headers, timeout=30):
        print(f"R2 bucket {config['bucket']} accepted the publish credentials")


def upload_r2_file(config, object_key, source, payload_sha256, content_type, *, cache_control=R2_CACHE_CONTROL):
    path = f"/{config['bucket']}/{object_key.lstrip('/')}"
    with source.open('rb') as contents:
        length = os.fstat(contents.fileno()).st_size
        if not 0 < length <= MAX_BYTES:
            raise PreviewError(f'R2 upload size falls outside the release limit for {source.name}')
        headers = r2_signed_headers(
            'PUT',
            path,
            payload_sha256,
            config,
            extra_headers={
                'Cache-Control': cache_control,
                'Content-Type': content_type,
            },
        )
        headers['Content-Length'] = str(length)
        with request('PUT', path, host=config['endpoint_host'], expected=200, headers=headers, body=contents, timeout=300):
            print(f"Mirrored {object_key} to R2 bucket {config['bucket']} ({length} bytes, SHA-256 {payload_sha256})")


def upload_r2_bytes(config, object_key, payload, content_type, *, cache_control):
    if not 0 < len(payload) <= MAX_METADATA:
        raise PreviewError(f'R2 metadata upload size invalid for {object_key}')
    payload_sha256 = hashlib.sha256(payload).hexdigest()
    path = f"/{config['bucket']}/{object_key.lstrip('/')}"
    headers = r2_signed_headers(
        'PUT',
        path,
        payload_sha256,
        config,
        extra_headers={
            'Cache-Control': cache_control,
            'Content-Type': content_type,
        },
    )
    headers['Content-Length'] = str(len(payload))
    with request('PUT', path, host=config['endpoint_host'], expected=200, headers=headers, body=payload, timeout=60):
        print(f"Published {object_key} to R2 bucket {config['bucket']} ({len(payload)} bytes, Cache-Control: {cache_control})")


def extract_minisign_signed_version(sig_text):
    for line in sig_text.splitlines():
        if line.startswith('trusted comment:'):
            comment = line[len('trusted comment:'):].strip()
            found = None
            for token in comment.split('\t'):
                if token.startswith('version:'):
                    val = token[len('version:'):]
                    if not val or found is not None:
                        return None
                    found = val
            return found
    return None


def validate_minisign_signature(sig_text, version, filename):
    stripped = sig_text.strip()
    if not stripped or len(stripped) > 4096:
        raise PreviewError(f'invalid minisign signature for {filename}')
    signed_version = extract_minisign_signed_version(stripped)
    if signed_version != version:
        raise PreviewError(
            f'minisign trusted comment version mismatch for {filename}: expected {version}, got {signed_version!r}'
        )
    return stripped + '\n'


def fetch_existing_manifest(*, host=HOST):
    path = f'/{R2_MANIFEST_KEY}'
    try:
        with request(
            'GET',
            path,
            host=host,
            headers={'Accept-Encoding': 'identity', 'Cache-Control': 'no-cache'},
        ) as response:
            status = getattr(response, 'status', 200)
            if status == 404:
                return None
            data = response.read(MAX_METADATA + 1)
    except PreviewHTTPError as err:
        if err.status == 404:
            return None
        raise
    if len(data) > MAX_METADATA:
        raise PreviewError('existing latest.json exceeded the metadata limit')
    if not data.strip():
        return None
    parsed = json.loads(data.decode('utf-8'))
    if not isinstance(parsed, dict):
        raise PreviewError('existing latest.json is not a JSON object')
    return parsed


def build_update_manifest(
    version,
    public_host,
    updater_entries,
    *,
    existing_manifest=None,
    pub_date=None,
    notes=None,
):
    timestamp = pub_date or datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    platforms = {}
    resolved_notes = notes
    if existing_manifest is not None:
        if not isinstance(existing_manifest, dict):
            raise PreviewError('existing latest.json is not a JSON object')
        if existing_manifest.get('version') == version:
            existing_platforms = existing_manifest.get('platforms')
            if not isinstance(existing_platforms, dict):
                raise PreviewError('existing latest.json platforms field is invalid')
            for key, value in existing_platforms.items():
                if key not in MANIFEST_KEY_TO_PLATFORM or not isinstance(value, dict):
                    raise PreviewError(f'existing latest.json contains invalid platform entry {key!r}')
                platforms[key] = dict(value)
            if resolved_notes is None and isinstance(existing_manifest.get('notes'), str):
                resolved_notes = existing_manifest['notes']
    for manifest_key, entry in sorted(updater_entries.items()):
        filename = entry['filename']
        platforms[manifest_key] = {
            'url': f'https://{public_host}{PUBLIC}/{version}/{filename}',
            'signature': entry['signature'],
            'sha256': entry['sha256'],
            'size': entry['size'],
        }
    return {
        'version': version,
        'pub_date': timestamp,
        'notes': resolved_notes or f'Korvexor Gateway v{version}',
        'platforms': dict(sorted(platforms.items())),
    }


def verify_public_sig(version, filename, expected_sig_bytes, *, host=HOST):
    path = f'{PUBLIC}/{version}/{filename}.sig'
    with request('GET', path, host=host, headers={'Accept-Encoding': 'identity'}) as response:
        actual = response.read(4097)
    if actual != expected_sig_bytes:
        raise PreviewError(f'public minisign signature differs for {filename}')
    print(f'Public readback of {filename}.sig from {host} verified')


def verify_public_manifest(
    expected_bytes,
    version,
    *,
    host=HOST,
    expected_platforms=None,
    max_wait_secs=75,
    poll_interval_secs=5,
    monotonic=time.monotonic,
    sleep=time.sleep,
):
    path = f'/{R2_MANIFEST_KEY}'
    deadline = monotonic() + max_wait_secs
    last_error = 'public latest.json manifest readback differs from uploaded payload'
    while True:
        try:
            with request(
                'GET',
                path,
                host=host,
                headers={'Accept-Encoding': 'identity', 'Cache-Control': 'no-cache'},
            ) as response:
                actual = response.read(MAX_METADATA + 1)
            if actual == expected_bytes:
                break
            last_error = 'public latest.json manifest readback differs from uploaded payload'
        except (PreviewError, HTTPException, OSError) as err:
            last_error = str(err) or f'manifest readback error ({type(err).__name__})'

        remaining = deadline - monotonic()
        if remaining <= 0:
            raise PreviewError(last_error)
        sleep(min(poll_interval_secs, remaining))

    parsed = json.loads(actual.decode('utf-8'))
    if parsed.get('version') != version:
        raise PreviewError('public latest.json version mismatch')
    platforms = parsed.get('platforms')
    if not isinstance(platforms, dict) or not platforms:
        raise PreviewError('public latest.json missing required platform entries')
    if expected_platforms is not None:
        required_keys = set(expected_platforms)
        if not required_keys or not required_keys.issubset(platforms):
            raise PreviewError('public latest.json missing required platform entries')
    print(
        f"Public readback of {R2_MANIFEST_KEY} from {host} verified "
        f"(v{version}, platforms={','.join(sorted(platforms))})"
    )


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


def verify_public_file(version, filename, expected_digest, *, host=HOST, save_dir=None):
    path = f'{PUBLIC}/{version}/{filename}'
    digest = hashlib.sha256()
    total = 0
    saved_artifact = (save_dir / filename) if save_dir is not None else None
    with request('GET', path, host=host, headers={'Accept-Encoding': 'identity'}) as response:
        if saved_artifact is not None:
            with saved_artifact.open('wb') as output:
                while chunk := response.read(1024 * 1024):
                    total += len(chunk)
                    if total > MAX_BYTES:
                        raise PreviewError(f'public download exceeds the limit for {filename}')
                    digest.update(chunk)
                    output.write(chunk)
        else:
            while chunk := response.read(1024 * 1024):
                total += len(chunk)
                if total > MAX_BYTES:
                    raise PreviewError(f'public download exceeds the limit for {filename}')
                digest.update(chunk)
    if not total or digest.hexdigest() != expected_digest:
        raise PreviewError(f'public download SHA-256 differs for {filename}')
    with request('GET', f'{path}.sha256', host=host) as response:
        sidecar_raw = response.read(512)
        sidecar = sidecar_raw.decode('ascii').split()
    if sidecar != [expected_digest, filename]:
        raise PreviewError(f'public SHA-256 sidecar differs for {filename}')
    if save_dir is not None:
        (save_dir / f'{filename}.sha256').write_text(f'{expected_digest}  {filename}\n', encoding='ascii')
    print(f'Public readback of {filename} from {host} verified ({total} bytes, SHA-256 {expected_digest})')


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


def release_notes(version, *, download_host=HOST, published_platforms=None):
    all_names = artifact_names(version)
    if published_platforms is None:
        published = tuple(PACKAGE_TYPES)
    else:
        published_set = set(published_platforms)
        unknown = published_set - set(PACKAGE_TYPES)
        if unknown:
            raise PreviewError(f'unsupported release note platforms: {sorted(unknown)}')
        published = tuple(p for p in PACKAGE_TYPES if p in published_set)
        if not published:
            raise PreviewError('release notes require at least one published platform')
    downloads = []
    for platform in published:
        filename = all_names[platform]
        label = PLATFORM_LABELS[platform]
        url = f'https://{download_host}{PUBLIC}/{version}/{filename}'
        downloads.append(f'- **{label}** · [下载安装包]({url}) · [SHA-256]({url}.sha256)')
    pending = [PLATFORM_LABELS[p] for p in PACKAGE_TYPES if p not in published]
    lines = [f'# Korvexor Gateway Desktop v{version}', '', '## 完整安装包', '', *downloads, '']
    if pending:
        lines.extend([
            f'其他平台构建将异步补齐并自动合并到更新清单（待补齐：{"、".join(pending)}）。',
            '',
        ])
    lines.extend([
        'Windows 预览包使用自签名证书。首次从 0.1.6 或更早的当前用户版迁移时，先恢复客户端配置并卸载旧版，再运行新版 MSI。', '',
        'macOS 14 或更新版本请使用对应架构的 DMG，并将应用拖入「应用程序」。预览包使用临时签名。', '',
        '本预览版通过完整安装包手动安装或更新。', '',
    ])
    return '\n'.join(lines)


def _is_immutable_release_error(stderr, stdout=''):
    combined = f'{stderr}\n{stdout}'.lower()
    if 'immutable' in combined:
        return True
    return ('422' in combined or '403' in combined) and 'release' in combined and (
        'cannot be edited' in combined
        or 'cannot edit' in combined
        or 'cannot be modified' in combined
        or 'read-only' in combined
    )


def _validate_github_release_metadata(release, tag, sha):
    if (tag_source(tag) != sha or release['tagName'] != tag or not release['isPrerelease']
            or release['isDraft'] or release['assets']):
        raise PreviewError('GitHub Release did not match the verified link-only preview')


def publish_github_release(version, sha, *, download_host=HOST, published_platforms=None):
    all_names = artifact_names(version)
    if published_platforms is None:
        requested_platforms = tuple(PACKAGE_TYPES)
    else:
        requested_set = set(published_platforms)
        unknown = requested_set - set(PACKAGE_TYPES)
        if unknown:
            raise PreviewError(f'unsupported release platforms: {sorted(unknown)}')
        requested_platforms = tuple(p for p in PACKAGE_TYPES if p in requested_set)
        if not requested_platforms:
            raise PreviewError('GitHub Release requires at least one published platform')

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
            notes.write_text(
                release_notes(version, download_host=download_host, published_platforms=requested_platforms),
                encoding='utf-8',
            )
            subprocess.run(command + [
                'create', tag, '--repo', REPOSITORY, '--target', sha, '--prerelease', '--latest=false',
                '--title', f'Korvexor Gateway Desktop {tag}', '--notes-file', str(notes),
            ], check=True, timeout=30)
        result = subprocess.run(lookup, check=True, capture_output=True, text=True, encoding='utf-8', timeout=30)
        release = json.loads(result.stdout)
        _validate_github_release_metadata(release, tag, sha)
        if any(f'https://{download_host}{PUBLIC}/{version}/{all_names[p]}.sha256' not in release['body']
               for p in requested_platforms):
            raise PreviewError('GitHub Release did not match the verified link-only preview')
        print(release['url'])
        return

    release = json.loads(result.stdout)
    _validate_github_release_metadata(release, tag, sha)
    existing_body_platforms = {
        platform for platform, name in all_names.items()
        if f'https://{download_host}{PUBLIC}/{version}/{name}.sha256' in release['body']
    }
    merged_platforms = tuple(
        p for p in PACKAGE_TYPES if p in existing_body_platforms or p in set(requested_platforms)
    )
    if set(requested_platforms).issubset(existing_body_platforms):
        print(release['url'])
        return

    with TemporaryDirectory() as folder:
        notes = Path(folder) / 'notes.md'
        notes.write_text(
            release_notes(version, download_host=download_host, published_platforms=merged_platforms),
            encoding='utf-8',
        )
        edit_result = subprocess.run(
            command + ['edit', tag, '--repo', REPOSITORY, '--notes-file', str(notes)],
            capture_output=True,
            text=True,
            encoding='utf-8',
            timeout=30,
        )
    if edit_result.returncode:
        if _is_immutable_release_error(edit_result.stderr, edit_result.stdout):
            print(
                f'GitHub Release {tag} is immutable and could not be edited during backfill; '
                f'R2 artifacts and {R2_MANIFEST_KEY} are already live and verified ({release["url"]})'
            )
            return
        detail = (edit_result.stderr or edit_result.stdout).strip() or f'exit {edit_result.returncode}'
        raise PreviewError(f'GitHub Release {tag} update failed: {detail}')

    result = subprocess.run(lookup, check=True, capture_output=True, text=True, encoding='utf-8', timeout=30)
    release = json.loads(result.stdout)
    _validate_github_release_metadata(release, tag, sha)
    if any(f'https://{download_host}{PUBLIC}/{version}/{all_names[p]}.sha256' not in release['body']
           for p in merged_platforms):
        raise PreviewError('GitHub Release did not match the verified link-only preview')
    print(release['url'])


def mirror_release_to_r2(config, version, digests, staging_dir):
    prefix = f"{PUBLIC.lstrip('/')}/{version}"
    for filename, digest in digests.items():
        artifact_path = staging_dir / filename
        sidecar_path = staging_dir / f'{filename}.sha256'
        upload_r2_file(config, f'{prefix}/{filename}', artifact_path, digest, 'application/octet-stream')
        sidecar_digest = hashlib.sha256(sidecar_path.read_bytes()).hexdigest()
        upload_r2_file(config, f'{prefix}/{filename}.sha256', sidecar_path, sidecar_digest, 'text/plain; charset=utf-8')
        verify_public_file(version, filename, digest, host=config['public_host'])


def stage_artifact(version, platform, source, output_dir):
    filename, expected_suffix = stage_filename(version, platform)
    if source.is_symlink() or not source.name.endswith(f'.{expected_suffix}') or not source.is_file():
        raise PreviewError('installer type does not match the release platform')
    with source.open('rb') as contents:
        length = os.fstat(contents.fileno()).st_size
        if not 0 < length <= MAX_BYTES:
            raise PreviewError('installer size falls outside the release limit')
        digest = hashlib.file_digest(contents, 'sha256').hexdigest()
    output_dir.mkdir(parents=True, exist_ok=True)
    target = output_dir / filename
    if source.resolve() != target.resolve():
        shutil.copyfile(source, target)
    (output_dir / f'{filename}.sha256').write_text(f'{digest}  {filename}\n', encoding='ascii')
    print(f'Staged {filename} ({length} bytes, SHA-256 {digest})')
    return digest


def _verify_staged_file(staging_dir, filename):
    artifact_path = staging_dir / filename
    sidecar_path = staging_dir / f'{filename}.sha256'
    if artifact_path.is_symlink() or not artifact_path.is_file():
        raise PreviewError(f'missing staged installer {filename}')
    if sidecar_path.is_symlink() or not sidecar_path.is_file():
        raise PreviewError(f'missing staged SHA-256 sidecar for {filename}')
    with artifact_path.open('rb') as contents:
        length = os.fstat(contents.fileno()).st_size
        if not 0 < length <= MAX_BYTES:
            raise PreviewError(f'staged installer size falls outside the release limit for {filename}')
        actual = hashlib.file_digest(contents, 'sha256').hexdigest()
    sidecar = sidecar_path.read_text(encoding='ascii').split()
    if sidecar != [actual, filename]:
        raise PreviewError(f'staged SHA-256 sidecar differs for {filename}')
    return actual, length


def verify_staged_dir(version, staging_dir, *, platforms='all'):
    digests = {}
    for filename in artifact_names(version, platforms=platforms).values():
        actual, _ = _verify_staged_file(staging_dir, filename)
        digests[filename] = actual
    return digests


def verify_staged_updater_dir(version, staging_dir, *, platforms='all'):
    entries = {}
    for _, (manifest_key, filename) in updater_artifact_names(version, platforms=platforms).items():
        actual_sha, size = _verify_staged_file(staging_dir, filename)
        sig_path = staging_dir / f'{filename}.sig'
        if sig_path.is_symlink() or not sig_path.is_file():
            raise PreviewError(f'missing minisign signature sidecar for {filename}')
        sig_text = validate_minisign_signature(sig_path.read_text(encoding='utf-8'), version, filename)
        entries[manifest_key] = {
            'filename': filename,
            'sha256': actual_sha,
            'size': size,
            'signature': sig_text.strip(),
            'sig_bytes': sig_path.read_bytes(),
            'sig_path': sig_path,
        }
    return entries


def publish_r2(version, sha, staging_dir, *, with_updater=False, platforms='all'):
    selected = selected_platforms(platforms)
    if (existing := tag_source(f'v{version}')) is not None and existing != sha:
        raise PreviewError('GitHub tag already belongs to a different source commit')
    r2 = r2_config(required=True)
    digests = verify_staged_dir(version, staging_dir, platforms=platforms)
    updater_entries = verify_staged_updater_dir(version, staging_dir, platforms=platforms) if with_updater else None

    mirror_release_to_r2(r2, version, digests, staging_dir)

    published_platforms = selected
    if updater_entries is not None:
        prefix = f"{PUBLIC.lstrip('/')}/{version}"
        # Upload macOS .app.tar.gz archives (not already uploaded by mirror_release_to_r2) and all .sig files.
        for entry in updater_entries.values():
            filename = entry['filename']
            if filename not in digests:
                artifact_path = staging_dir / filename
                sidecar_path = staging_dir / f'{filename}.sha256'
                upload_r2_file(r2, f'{prefix}/{filename}', artifact_path, entry['sha256'], 'application/octet-stream')
                sidecar_digest = hashlib.sha256(sidecar_path.read_bytes()).hexdigest()
                upload_r2_file(
                    r2,
                    f'{prefix}/{filename}.sha256',
                    sidecar_path,
                    sidecar_digest,
                    'text/plain; charset=utf-8',
                )
                verify_public_file(version, filename, entry['sha256'], host=r2['public_host'])

            sig_digest = hashlib.sha256(entry['sig_bytes']).hexdigest()
            upload_r2_file(
                r2,
                f'{prefix}/{filename}.sig',
                entry['sig_path'],
                sig_digest,
                'text/plain; charset=utf-8',
            )
            verify_public_sig(version, filename, entry['sig_bytes'], host=r2['public_host'])

        # Fetch existing latest.json so same-version backfills merge platforms without losing prior ones.
        existing_manifest = fetch_existing_manifest(host=r2['public_host'])
        manifest = build_update_manifest(
            version,
            r2['public_host'],
            updater_entries,
            existing_manifest=existing_manifest,
        )
        manifest_bytes = (json.dumps(manifest, indent=2, sort_keys=True) + '\n').encode('utf-8')
        upload_r2_bytes(
            r2,
            R2_MANIFEST_KEY,
            manifest_bytes,
            'application/json; charset=utf-8',
            cache_control=R2_MANIFEST_CACHE_CONTROL,
        )
        verify_public_manifest(
            manifest_bytes,
            version,
            host=r2['public_host'],
            expected_platforms=set(updater_entries),
        )
        published_platforms = tuple(
            p for p in PACKAGE_TYPES
            if p in selected or any(MANIFEST_KEY_TO_PLATFORM[k] == p for k in manifest['platforms'])
        )

    publish_github_release(
        version,
        sha,
        download_host=r2['public_host'],
        published_platforms=published_platforms,
    )


def finalize(version, sha):
    if (existing := tag_source(f'v{version}')) is not None and existing != sha:
        raise PreviewError('GitHub tag already belongs to a different source commit')
    r2 = r2_config()
    with request('POST', f'{INTAKE}/{version}/publish', headers=auth_headers(), body=b'', timeout=185) as response:
        receipt = response_json(response)
    digests = verify_receipt(receipt, version, sha)
    if r2 is not None:
        with TemporaryDirectory() as folder:
            staging_dir = Path(folder)
            for filename, digest in digests.items():
                verify_public_file(version, filename, digest, save_dir=staging_dir)
            mirror_release_to_r2(r2, version, digests, staging_dir)
        publish_github_release(version, sha, download_host=r2['public_host'])
    else:
        for filename, digest in digests.items():
            verify_public_file(version, filename, digest)
        publish_github_release(version, sha)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('version')
    commands = parser.add_subparsers(dest='command', required=True)
    plan_cmd = commands.add_parser('plan')
    plan_cmd.add_argument('--platforms', choices=tuple(PLATFORM_SELECTIONS), default='all')
    commands.add_parser('probe')
    commands.add_parser('probe-r2')
    stage = commands.add_parser('stage')
    stage.add_argument('platform', choices=STAGE_TYPES)
    stage.add_argument('file', type=Path)
    stage.add_argument('output_dir', type=Path)
    send = commands.add_parser('upload')
    send.add_argument('platform', choices=PACKAGE_TYPES)
    send.add_argument('file', type=Path)
    pub_r2 = commands.add_parser('publish-r2')
    pub_r2.add_argument('staging_dir', type=Path)
    pub_r2.add_argument('--with-updater', action='store_true')
    pub_r2.add_argument('--platforms', choices=tuple(PLATFORM_SELECTIONS), default='all')
    commands.add_parser('finalize')
    args = parser.parse_args()

    sha = release_source(args.version)
    if args.command == 'plan':
        macos_matrix = json.dumps(macos_matrix_for_platforms(args.platforms), separators=(',', ':'))
        with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8') as output:
            output.write(f'version={args.version}\n')
            output.write(f'macos_matrix={macos_matrix}\n')
        print(f'Preview version {args.version} pinned to {sha} (platforms={args.platforms})')
    elif args.command == 'probe':
        check_intake()
        r2 = r2_config()
        if r2 is not None:
            check_r2(r2)
    elif args.command == 'probe-r2':
        check_r2(r2_config(required=True))
    elif args.command == 'stage':
        stage_artifact(args.version, args.platform, args.file, args.output_dir)
    elif args.command == 'upload':
        upload(args.version, args.platform, args.file)
    elif args.command == 'publish-r2':
        publish_r2(
            args.version,
            sha,
            args.staging_dir,
            with_updater=args.with_updater,
            platforms=args.platforms,
        )
    else:
        finalize(args.version, sha)


if __name__ == '__main__':
    try:
        main()
    except PreviewError as error:
        sys.exit(f'Desktop preview release failed: {error}')
    except (HTTPException, KeyError, OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f'Desktop preview release failed ({type(error).__name__})')
