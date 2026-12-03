"""Probe or transfer a verified DMG to the release HTTPS intake."""

import hashlib
from http.client import HTTPSConnection
import json
import os
from pathlib import Path
import re
import sys


def main(argv):
    config = json.loads(os.environ['DESKTOP_PREVIEW_UPLOAD'])
    token = config['token']
    if not re.fullmatch(r'[0-9a-f]{64}', token):
        raise ValueError('invalid preview intake credential')
    route = config['path']
    if not re.fullmatch(r'/v1/desktop-preview-intake/[0-9a-f]{32}', route):
        raise ValueError('invalid preview intake route')
    context = HTTPSConnection('api.korvexor.cn', timeout=180)
    headers = {'Authorization': 'Bearer ' + token}
    try:
        if not argv:
            context.request('GET', route, headers=headers)
        else:
            arch, file = argv
            if arch not in ('arm64', 'x86_64'):
                raise ValueError('invalid preview architecture')
            source = Path(file)
            length = source.stat().st_size
            if source.suffix != '.dmg' or not 0 < length <= 256 * 1024 * 1024:
                raise ValueError('invalid preview DMG size or extension')
            with source.open('rb') as body:
                digest = hashlib.file_digest(body, 'sha256').hexdigest()
                body.seek(0)
                headers.update({'Content-Length': str(length), 'Content-Type': 'application/octet-stream',
                                'X-Preview-Arch': arch, 'X-Preview-SHA256': digest})
                context.request('PUT', route, body=body, headers=headers)
        response = context.getresponse()
        if response.status != 204:
            raise ValueError(f'preview intake returned HTTP {response.status}')
        print(f'Preview DMG received ({arch}, SHA-256 {digest})' if argv else 'External preview intake is ready')
    finally:
        context.close()


if __name__ == '__main__':
    try:
        main(sys.argv[1:])
    except (KeyError, OSError, ValueError) as error:
        sys.exit(f'Preview transfer failed: {error}')
