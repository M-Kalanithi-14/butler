"""Offline assembly checks. No signing tool, key or network required."""
import base64
import contextlib
import hashlib
import io
import json
import os
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch

import linux_release as release


def fixture_tool(args, **kwargs):
    # Stand in for signer and verifier with a content marker, not a real signature.
    if args[0] == 'fixture':
        path = args[-1]
        Path(str(path) + '.sig').write_bytes(base64.b64encode(path.read_bytes()))
    else:
        assert args[0] == 'minisign'
        if args[args.index('-m') + 1].read_bytes() != args[args.index('-x') + 1].read_bytes():
            raise ValueError('changed bytes')


class Assembly(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.tmp = self.root / 'tmp'
        self.tmp.mkdir()
        self.enterContext(patch.object(release.subprocess, 'run', fixture_tool))
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))

    def assemble(self, product):
        cli = product == 'Butler'
        if cli:
            version = release.tomllib.loads((release.ROOT / 'Cargo.toml').read_text('utf8'))['workspace']['package']['version']
        else:
            version = json.loads((release.ROOT / 'crates/butler-gui/src-tauri/tauri.conf.json').read_bytes())['version']
        tag = ('v' if cli else 'alfred-v') + version
        binary = f'butler-{version}-linux-x64' if cli else f'Alfred_{version}_amd64.AppImage'
        for name in [binary, f'{product}-THIRD-PARTY.txt', f'{product}_{version}-1_amd64.deb', f'{product}-{version}-1.x86_64.rpm']:
            (self.root / name).write_bytes(name.encode())
        if not cli:
            fixture_tool(['fixture', self.root / binary])
        with patch.dict(os.environ, GITHUB_ACTIONS='true', TAURI_SIGNER='fixture', GITHUB_REF='refs/heads/main'):
            with self.assertRaisesRegex(SystemExit, 'release tag'):
                release.release(self.root, product, version, True, self.tmp)
            os.environ['GITHUB_REF'] = 'refs/tags/' + tag
            release.release(self.root, product, version, True, self.tmp)
        self.verify = lambda: release.release(self.root, product, version, False, self.tmp)
        self.verify()
        return version, binary

    def test_butler(self):
        version, binary = self.assemble('Butler')
        entry = json.loads((self.root / 'butler-linux.json').read_bytes())
        digest = hashlib.sha256((self.root / binary).read_bytes()).hexdigest()
        self.assertEqual(entry['sha256'], digest)
        self.assertEqual(base64.b64decode(entry['manifest_signature']), f'butler-linux-x64\n{version}\n{digest}\n'.encode())
        with tarfile.open(self.root / (binary + '.tar.gz')) as archive:
            self.assertEqual(archive.extractfile(binary + '.sig').read().decode(), entry['signature'])
        script = self.root / 'install.sh'
        original = script.read_bytes()
        for pin in [f"BV='{version}'", f"BSHA='{digest}'"]:
            self.assertIn(pin.encode(), original)
            script.write_bytes(original.replace(pin.encode(), b'wrong'))
            with self.assertRaisesRegex(SystemExit, 'install.sh differs'):
                self.verify()
        script.write_bytes(original)
        (self.root / binary).write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError, 'changed bytes'):
            self.verify()

    def test_alfred(self):
        _, binary = self.assemble('Alfred')
        entry = json.loads((self.root / 'alfred-linux.json').read_bytes())['platforms']['linux-x86_64']
        self.assertTrue(entry['url'].endswith('/' + binary))
        next(self.root.glob('*.rpm')).write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError, 'changed bytes'):
            self.verify()


if __name__ == '__main__':
    unittest.main()
