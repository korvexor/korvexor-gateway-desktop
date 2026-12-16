import hashlib
import importlib.util
import io
import json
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


if __name__ == '__main__':
    unittest.main()
