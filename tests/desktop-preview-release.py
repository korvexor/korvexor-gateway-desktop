import hashlib
import importlib.util
import io
import json
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / 'scripts/desktop-preview-release.py'
spec = importlib.util.spec_from_file_location('preview', SCRIPT)
preview = importlib.util.module_from_spec(spec)
spec.loader.exec_module(preview)


class PreviewReleaseTests(unittest.TestCase):
    def setUp(self):
        self.version = '0.1.8'
        self.sha = 'a' * 40
        self.artifacts = {name: 'b' * 64 for name in preview.artifact_names(self.version).values()}
        self.receipt = {
            'mode': 'manual_preview', 'version': self.version, 'sourceSha': self.sha,
            'sha256': self.artifacts.copy(),
        }

    def test_receipt_requires_every_package_from_the_requested_source(self):
        self.assertEqual(preview.verify_receipt(self.receipt, self.version, self.sha), self.artifacts)
        for broken in [
            {**self.receipt, 'sourceSha': 'c' * 40},
            {**self.receipt, 'version': '0.1.9'},
            {**self.receipt, 'sha256': {}},
            {**self.receipt, 'sha256': {**self.artifacts, 'extra.zip': 'c' * 64}},
            {**self.receipt, 'sha256': dict.fromkeys(self.artifacts, '../../../windows.msi')},
        ]:
            with self.subTest(receipt=broken), self.assertRaises(ValueError):
                preview.verify_receipt(broken, self.version, self.sha)

    def test_public_readback_requires_actual_bytes_and_matching_sidecar(self):
        data = b'complete fixture package'
        name = next(iter(self.artifacts))
        digest = hashlib.sha256(data).hexdigest()
        with patch.object(preview, 'request', side_effect=[io.BytesIO(data), io.BytesIO(f'{digest}  {name}\n'.encode())]):
            preview.verify_public_file(self.version, name, digest)
        for responses in [
            [io.BytesIO(b'wrong')],
            [io.BytesIO(data), io.BytesIO(f'{digest}  unrelated.msi\n'.encode())],
        ]:
            with patch.object(preview, 'request', side_effect=responses), self.assertRaises(ValueError):
                preview.verify_public_file(self.version, name, digest)

    def test_release_cannot_run_from_a_different_branch_or_version(self):
        env = {
            'GITHUB_REPOSITORY': preview.REPOSITORY,
            'GITHUB_REF': 'refs/heads/main',
            'GITHUB_EVENT_NAME': 'workflow_dispatch',
            'GITHUB_SHA': self.sha,
        }
        with patch.dict('os.environ', env, clear=True), patch.object(preview, 'app_version', return_value=self.version), \
                patch.object(preview, 'git_head', return_value=self.sha):
            self.assertEqual(preview.release_source(self.version), self.sha)
            with self.assertRaises(ValueError):
                preview.release_source('0.1.8/../../malicious')
            with self.assertRaises(ValueError):
                preview.release_source('0.1.9')
            with patch.dict('os.environ', {'GITHUB_REF': 'refs/heads/unreviewed'}), self.assertRaises(ValueError):
                preview.release_source(self.version)

    def test_identity_credential_is_sent_only_to_the_github_actions_endpoint(self):
        env = {
            'ACTIONS_ID_TOKEN_REQUEST_URL': 'https://pipelines.actions.githubusercontent.com/token?api-version=2',
            'ACTIONS_ID_TOKEN_REQUEST_TOKEN': 'runner.fixture',
        }
        with patch.dict('os.environ', env, clear=True), \
                patch.object(preview, 'request', return_value=io.BytesIO(b'{"value":"id.token.fixture"}')) as request:
            self.assertEqual(preview.auth_headers(), {'Authorization': 'Bearer id.token.fixture'})
            request.assert_called_once_with(
                'GET', '/token?api-version=2&audience=korvexor-desktop-preview',
                host='pipelines.actions.githubusercontent.com', headers={'Authorization': 'Bearer runner.fixture'},
            )
            with patch.dict('os.environ', {'ACTIONS_ID_TOKEN_REQUEST_URL': 'https://example.com/token'}):
                with self.assertRaises(ValueError):
                    preview.auth_headers()
            self.assertEqual(request.call_count, 1)

    def test_finalizer_does_not_create_release_when_readback_fails(self):
        with patch.object(preview, 'auth_headers', return_value={}), \
                patch.object(preview, 'tag_source', return_value=None), \
                patch.object(preview, 'request', return_value=io.BytesIO(json.dumps(self.receipt).encode())), \
                patch.object(preview, 'verify_public_file', side_effect=ValueError('download differs')), \
                patch.object(preview, 'publish_github_release') as release:
            with self.assertRaisesRegex(ValueError, 'download differs'):
                preview.finalize(self.version, self.sha)
            release.assert_not_called()

    def test_app_version_reads_cargo_toml_and_requires_matching_lockfile(self):
        with TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'Cargo.toml').write_text(
                f'[package]\nname = "{preview.PRODUCT}"\nversion = "0.2.0"\n',
                encoding='utf-8',
            )
            (root / 'Cargo.lock').write_text(
                f'[[package]]\nname = "{preview.PRODUCT}"\nversion = "0.2.0"\n',
                encoding='utf-8',
            )
            with patch.object(preview, 'ROOT', root):
                self.assertEqual(preview.app_version(), '0.2.0')

            (root / 'Cargo.lock').write_text(
                f'[[package]]\nname = "{preview.PRODUCT}"\nversion = "0.1.9"\n',
                encoding='utf-8',
            )
            with patch.object(preview, 'ROOT', root), self.assertRaisesRegex(
                ValueError, 'Cargo and lockfile versions disagree'
            ):
                preview.app_version()

    def test_r2_config_validates_complete_or_disabled_and_rejects_partial(self):
        with patch.dict('os.environ', {}, clear=True):
            self.assertIsNone(preview.r2_config())
        with patch.dict('os.environ', {'R2_ACCOUNT_ID': '3' * 32}, clear=True):
            with self.assertRaisesRegex(ValueError, 'incomplete R2 configuration'):
                preview.r2_config()
        valid_env = {
            'R2_ACCOUNT_ID': '0123456789abcdef0123456789abcdef',
            'R2_ACCESS_KEY_ID': 'ak-test-123',
            'R2_SECRET_ACCESS_KEY': 'sk-secret-456',
        }
        with patch.dict('os.environ', valid_env, clear=True):
            cfg = preview.r2_config()
            self.assertEqual(cfg['bucket'], 'korvexor-downloads')
            self.assertEqual(cfg['public_host'], 'dl.korvexor.com')
            self.assertEqual(cfg['endpoint_host'], '0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com')
        with patch.dict('os.environ', {**valid_env, 'R2_ACCOUNT_ID': 'not-hex'}, clear=True):
            with self.assertRaisesRegex(ValueError, 'invalid R2_ACCOUNT_ID'):
                preview.r2_config()
        with patch.dict('os.environ', {**valid_env, 'R2_PUBLIC_HOST': 'https://dl.korvexor.com/path'}, clear=True):
            with self.assertRaisesRegex(ValueError, 'invalid R2_PUBLIC_HOST'):
                preview.r2_config()

    def test_r2_signed_headers_produces_sigv4_without_leaking_secret(self):
        cfg = {
            'account_id': '0123456789abcdef0123456789abcdef',
            'access_key_id': 'ak-test',
            'secret_access_key': 'super-secret-key-value',
            'bucket': 'korvexor-downloads',
            'endpoint_host': '0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com',
            'public_host': 'dl.korvexor.com',
        }
        digest = hashlib.sha256(b'payload').hexdigest()
        moment = datetime(2026, 12, 18, 3, 45, 0, tzinfo=timezone.utc)
        headers = preview.r2_signed_headers(
            'PUT',
            '/korvexor-downloads/v1/desktop-updates/artifacts/0.2.0/file.msi',
            digest,
            cfg,
            extra_headers={'Cache-Control': preview.R2_CACHE_CONTROL, 'Content-Type': 'application/octet-stream'},
            now=moment,
        )
        self.assertEqual(headers['x-amz-date'], '20261218T034500Z')
        self.assertEqual(headers['x-amz-content-sha256'], digest)
        self.assertIn('AWS4-HMAC-SHA256 Credential=ak-test/20261218/auto/s3/aws4_request', headers['Authorization'])
        self.assertIn('SignedHeaders=cache-control;content-type;host;x-amz-content-sha256;x-amz-date', headers['Authorization'])
        self.assertNotIn('super-secret-key-value', headers['Authorization'])

    def test_finalize_mirrors_verified_artifacts_to_r2_and_links_r2_public_host(self):
        valid_env = {
            'R2_ACCOUNT_ID': '0123456789abcdef0123456789abcdef',
            'R2_ACCESS_KEY_ID': 'ak-test',
            'R2_SECRET_ACCESS_KEY': 'sk-test',
        }
        payloads = {name: f'binary-{name}'.encode('utf-8') for name in self.artifacts}
        digests = {name: hashlib.sha256(data).hexdigest() for name, data in payloads.items()}
        receipt = {
            'mode': 'manual_preview', 'version': self.version, 'sourceSha': self.sha, 'sha256': digests,
        }
        uploaded = []

        def fake_request(method, path, *, host=preview.HOST, expected=200, headers=None, body=None, timeout=60):
            if method == 'POST' and path.endswith('/publish'):
                return io.BytesIO(json.dumps(receipt).encode('utf-8'))
            if method == 'PUT' and host.endswith('.r2.cloudflarestorage.com'):
                raw = body.read()
                self.assertEqual(hashlib.sha256(raw).hexdigest(), headers['x-amz-content-sha256'])
                self.assertEqual(headers['Cache-Control'], preview.R2_CACHE_CONTROL)
                uploaded.append((path, raw, headers['Content-Type']))
                return io.BytesIO(b'')
            if method == 'GET' and path.startswith(f'{preview.PUBLIC}/{self.version}/'):
                tail = path.rsplit('/', 1)[-1]
                if tail.endswith('.sha256'):
                    name = tail[:-7]
                    return io.BytesIO(f'{digests[name]}  {name}\n'.encode('ascii'))
                return io.BytesIO(payloads[tail])
            raise AssertionError(f'unexpected request {method} {host}{path}')

        with patch.dict('os.environ', valid_env, clear=True), \
                patch.object(preview, 'auth_headers', return_value={}), \
                patch.object(preview, 'tag_source', return_value=None), \
                patch.object(preview, 'request', side_effect=fake_request), \
                patch.object(preview, 'publish_github_release') as publish:
            preview.finalize(self.version, self.sha)
            self.assertEqual(len(uploaded), 6)
            publish.assert_called_once_with(self.version, self.sha, download_host='dl.korvexor.com')
            notes = preview.release_notes(self.version, download_host='dl.korvexor.com')
            self.assertIn(f'https://dl.korvexor.com{preview.PUBLIC}/{self.version}/', notes)

    def test_finalize_aborts_before_publish_when_r2_config_is_incomplete(self):
        with patch.dict('os.environ', {'R2_ACCOUNT_ID': '0123456789abcdef0123456789abcdef'}, clear=True), \
                patch.object(preview, 'tag_source', return_value=None), \
                patch.object(preview, 'request') as req:
            with self.assertRaisesRegex(ValueError, 'incomplete R2 configuration'):
                preview.finalize(self.version, self.sha)
            req.assert_not_called()

    def test_stage_and_publish_r2_uploads_all_packages_and_verifies_public_readback(self):
        valid_env = {
            'R2_ACCOUNT_ID': '0123456789abcdef0123456789abcdef',
            'R2_ACCESS_KEY_ID': 'ak-test',
            'R2_SECRET_ACCESS_KEY': 'sk-test',
        }
        with TemporaryDirectory() as folder:
            root = Path(folder)
            src = root / 'src'
            staged = root / 'staged'
            src.mkdir()
            expected_bytes = {}
            expected_digests = {}
            for platform, filename in preview.artifact_names(self.version).items():
                raw = f'staged-{filename}'.encode('utf-8')
                source_file = src / f'raw-{platform}.{preview.PACKAGE_TYPES[platform]}'
                source_file.write_bytes(raw)
                digest = preview.stage_artifact(self.version, platform, source_file, staged)
                expected_bytes[filename] = raw
                expected_digests[filename] = digest

            uploaded = []

            def fake_request(method, path, *, host=preview.HOST, expected=200, headers=None, body=None, timeout=60):
                if method == 'PUT' and host.endswith('.r2.cloudflarestorage.com'):
                    raw = body.read()
                    self.assertEqual(hashlib.sha256(raw).hexdigest(), headers['x-amz-content-sha256'])
                    uploaded.append((path, raw, headers['Content-Type']))
                    return io.BytesIO(b'')
                if method == 'GET' and host == 'dl.korvexor.com':
                    tail = path.rsplit('/', 1)[-1]
                    if tail.endswith('.sha256'):
                        name = tail[:-7]
                        return io.BytesIO(f'{expected_digests[name]}  {name}\n'.encode('ascii'))
                    return io.BytesIO(expected_bytes[tail])
                raise AssertionError(f'unexpected request {method} {host}{path}')

            with patch.dict('os.environ', valid_env, clear=True), \
                    patch.object(preview, 'tag_source', return_value=None), \
                    patch.object(preview, 'request', side_effect=fake_request), \
                    patch.object(preview, 'publish_github_release') as publish:
                preview.publish_r2(self.version, self.sha, staged)
                self.assertEqual(len(uploaded), 6)
                publish.assert_called_once_with(self.version, self.sha, download_host='dl.korvexor.com')

            # Tampering with staged artifact fails closed before touching R2
            first_name = next(iter(expected_bytes))
            (staged / first_name).write_bytes(b'tampered')
            with patch.dict('os.environ', valid_env, clear=True), \
                    patch.object(preview, 'tag_source', return_value=None), \
                    patch.object(preview, 'request') as req:
                with self.assertRaisesRegex(ValueError, 'staged SHA-256 sidecar differs'):
                    preview.publish_r2(self.version, self.sha, staged)
                req.assert_not_called()

    def test_r2_config_required_rejects_empty_env(self):
        with patch.dict('os.environ', {}, clear=True):
            with self.assertRaisesRegex(ValueError, 'missing R2 configuration'):
                preview.r2_config(required=True)

    def test_validate_minisign_signature_requires_matching_tab_version(self):
        good_sig = (
            'untrusted comment: signature from minisign secret key\n'
            'RUQBAgMEBQYHCKgrpMz6hHHE51DsyCl969L1xyIegz68BP11UqaTR3hOdR+05OUHDID308+TNb7DQwxUsTTsvHYx5kziJLxsXw0=\n'
            'trusted comment: timestamp:1700000000\tfile:korvexor-gateway-desktop-0.4.0-windows-x64.msi\tversion:0.4.0\n'
            'JIpe8cuMr7isyTwtXHY8Twrk4XQALImve6E0lMa+s2eCOE8xgsiB4Y5NOUrxBNl+4O6o1PHvKM3rhzxO8SyLAg==\n'
        )
        self.assertTrue(preview.validate_minisign_signature(good_sig, '0.4.0', 'app.msi'))
        with self.assertRaisesRegex(ValueError, 'version mismatch'):
            preview.validate_minisign_signature(good_sig, '0.4.1', 'app.msi')
        with self.assertRaisesRegex(ValueError, 'version mismatch'):
            preview.validate_minisign_signature(
                good_sig.replace('\tversion:0.4.0', ' version:0.4.0'), '0.4.0', 'app.msi'
            )

    def test_publish_r2_with_updater_uploads_archives_sigs_and_non_immutable_latest_json(self):
        valid_env = {
            'R2_ACCOUNT_ID': '0123456789abcdef0123456789abcdef',
            'R2_ACCESS_KEY_ID': 'ak-test',
            'R2_SECRET_ACCESS_KEY': 'sk-test',
        }
        version = '0.4.0'
        with TemporaryDirectory() as folder:
            root = Path(folder)
            src = root / 'src'
            staged = root / 'staged'
            src.mkdir()

            expected_bytes = {}
            expected_digests = {}
            for stage_kind, (_, suffix) in preview.STAGE_TYPES.items():
                raw = f'payload-{stage_kind}'.encode('utf-8')
                source_file = src / f'raw-{stage_kind}.{suffix}'
                source_file.write_bytes(raw)
                digest = preview.stage_artifact(version, stage_kind, source_file, staged)
                fname, _ = preview.stage_filename(version, stage_kind)
                expected_bytes[fname] = raw
                expected_digests[fname] = digest

            expected_sigs = {}
            for _, (_, fname) in preview.updater_artifact_names(version).items():
                sig_bytes = (
                    'untrusted comment: signature from minisign secret key\n'
                    'RUQBAgMEBQYHCKgrpMz6hHHE51DsyCl969L1xyIegz68BP11UqaTR3hOdR+05OUHDID308+TNb7DQwxUsTTsvHYx5kziJLxsXw0=\n'
                    f'trusted comment: timestamp:1700000000\tfile:{fname}\tversion:{version}\n'
                    'JIpe8cuMr7isyTwtXHY8Twrk4XQALImve6E0lMa+s2eCOE8xgsiB4Y5NOUrxBNl+4O6o1PHvKM3rhzxO8SyLAg==\n'
                ).encode('utf-8')
                (staged / f'{fname}.sig').write_bytes(sig_bytes)
                expected_sigs[fname] = sig_bytes

            uploaded = []
            uploaded_manifest = {}

            def fake_request(method, path, *, host=preview.HOST, expected=200, headers=None, body=None, timeout=60):
                if method == 'PUT' and host.endswith('.r2.cloudflarestorage.com'):
                    raw = body if isinstance(body, bytes) else body.read()
                    self.assertEqual(hashlib.sha256(raw).hexdigest(), headers['x-amz-content-sha256'])
                    uploaded.append((path, headers['Cache-Control'], headers['Content-Type']))
                    if path.endswith('/v1/desktop-updates/latest.json'):
                        uploaded_manifest['bytes'] = raw
                    return io.BytesIO(b'')
                if method == 'GET' and host == 'dl.korvexor.com':
                    if path == '/v1/desktop-updates/latest.json':
                        return io.BytesIO(uploaded_manifest['bytes'])
                    tail = path.rsplit('/', 1)[-1]
                    if tail.endswith('.sha256'):
                        name = tail[:-7]
                        return io.BytesIO(f'{expected_digests[name]}  {name}\n'.encode('ascii'))
                    if tail.endswith('.sig'):
                        name = tail[:-4]
                        return io.BytesIO(expected_sigs[name])
                    return io.BytesIO(expected_bytes[tail])
                raise AssertionError(f'unexpected request {method} {host}{path}')

            with patch.dict('os.environ', valid_env, clear=True), \
                    patch.object(preview, 'tag_source', return_value=None), \
                    patch.object(preview, 'request', side_effect=fake_request), \
                    patch.object(preview, 'publish_github_release') as publish:
                preview.publish_r2(version, self.sha, staged, with_updater=True)
                # 3 installers + 3 sha256 + 2 macos tar.gz + 2 sha256 + 3 sigs + 1 latest.json = 14 uploads
                self.assertEqual(len(uploaded), 14)
                # latest.json MUST be uploaded last with short non-immutable Cache-Control!
                last_path, last_cc, last_ct = uploaded[-1]
                self.assertEqual(last_path, '/korvexor-downloads/v1/desktop-updates/latest.json')
                self.assertEqual(last_cc, preview.R2_MANIFEST_CACHE_CONTROL)
                self.assertNotIn('immutable', last_cc)
                self.assertEqual(last_ct, 'application/json; charset=utf-8')
                manifest = json.loads(uploaded_manifest['bytes'].decode('utf-8'))
                self.assertEqual(manifest['version'], version)
                self.assertEqual(
                    set(manifest['platforms']),
                    {'windows-x86_64', 'darwin-aarch64', 'darwin-x86_64'},
                )
                for entry in manifest['platforms'].values():
                    self.assertTrue(entry['url'].startswith('https://dl.korvexor.com/v1/desktop-updates/artifacts/0.4.0/'))
                    self.assertEqual(len(entry['sha256']), 64)
                    self.assertGreater(entry['size'], 0)
                publish.assert_called_once_with(version, self.sha, download_host='dl.korvexor.com')

            # Missing .sig fails closed before touching R2.
            (staged / f'korvexor-gateway-desktop-{version}-windows-x64.msi.sig').unlink()
            with patch.dict('os.environ', valid_env, clear=True), \
                    patch.object(preview, 'tag_source', return_value=None), \
                    patch.object(preview, 'request') as req:
                with self.assertRaisesRegex(ValueError, 'missing minisign signature sidecar'):
                    preview.publish_r2(version, self.sha, staged, with_updater=True)
                req.assert_not_called()

    def test_verify_public_manifest_retries_through_cdn_cache_and_fails_after_timeout(self):
        expected = json.dumps({
            'version': '0.4.1',
            'pub_date': '2026-12-24T12:00:00Z',
            'notes': 'Korvexor Gateway v0.4.1',
            'platforms': {
                'windows-x86_64': {'url': 'https://dl.korvexor.com/a', 'signature': 's', 'sha256': '0' * 64, 'size': 1},
                'darwin-aarch64': {'url': 'https://dl.korvexor.com/b', 'signature': 's', 'sha256': '0' * 64, 'size': 1},
                'darwin-x86_64': {'url': 'https://dl.korvexor.com/c', 'signature': 's', 'sha256': '0' * 64, 'size': 1},
            },
        }).encode('utf-8')
        stale = b'{"version":"0.4.0","platforms":{}}'

        now = [0.0]
        sleeps = []

        def fake_monotonic():
            return now[0]

        def fake_sleep(secs):
            sleeps.append(secs)
            now[0] += secs

        # Succeeds when CDN refreshes on the 3rd attempt (within 75s window).
        with patch.object(
            preview,
            'request',
            side_effect=[io.BytesIO(stale), io.BytesIO(stale), io.BytesIO(expected)],
        ):
            preview.verify_public_manifest(
                expected,
                '0.4.1',
                host='dl.korvexor.com',
                max_wait_secs=75,
                poll_interval_secs=5,
                monotonic=fake_monotonic,
                sleep=fake_sleep,
            )
        self.assertEqual(sleeps, [5, 5])

        # Fails once deadline expires if manifest remains stale.
        now[0] = 0.0
        sleeps.clear()
        with patch.object(preview, 'request', side_effect=lambda *a, **kw: io.BytesIO(stale)):
            with self.assertRaisesRegex(ValueError, 'differs from uploaded payload'):
                preview.verify_public_manifest(
                    expected,
                    '0.4.1',
                    host='dl.korvexor.com',
                    max_wait_secs=15,
                    poll_interval_secs=5,
                    monotonic=fake_monotonic,
                    sleep=fake_sleep,
                )
        self.assertEqual(sleeps, [5, 5, 5])


if __name__ == '__main__':
    unittest.main()
