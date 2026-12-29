"""Assemble a tag's tested Linux assets on Actions; verify them again before staging."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DOWNLOAD = 'https://github.com/M-Kalanithi-14/butler/releases/download'


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def render(version, sha):
    text = (ROOT / 'install.sh').read_text('utf-8')
    for key, value in [('BV', version), ('BSHA', sha)]:
        text, count = re.subn(rf"(?m)^(    {key}=)'[^'\n]*'$", rf"\g<1>'{value}'", text)
        require(count == 1, f'install.sh: expected exactly one {key} assignment')
    require(len(text.splitlines()) <= 530 and '@BUTLER_' not in text, 'invalid install.sh')
    return text.encode()


def check_signature(path, public, tmp):
    sig = Path(str(path) + '.sig').read_text('ascii').strip()
    raw = tmp / 'signature.minisig'
    raw.write_bytes(base64.b64decode(sig, validate=True))
    subprocess.run(['minisign', '-Vq', '-m', path, '-p', public, '-x', raw], check=True,
                   stdout=subprocess.DEVNULL)
    return sig


def release(directory, product, version, build, tmp):
    cli = product == 'Butler'
    tag = ('v' if cli else 'alfred-v') + version
    require(re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version), 'invalid version')
    conf = json.loads((ROOT / 'crates/butler-gui/src-tauri/tauri.conf.json').read_text('utf-8'))
    actual = tomllib.loads((ROOT / 'Cargo.toml').read_text('utf-8'))['workspace']['package']['version'] if cli else conf['version']
    require(actual == version, f'{tag} does not match source version {actual}')
    key = conf['plugins']['updater']['pubkey']
    require(f'const PUBKEY_B64: &str = "{key}";' in (ROOT / 'crates/butler-cli/src/update.rs').read_text('utf-8'),
            'Butler and Alfred updater keys differ')
    public = tmp / 'updater.pub'
    public.write_bytes(base64.b64decode(key, validate=True))
    binary = directory / (f'butler-{version}-linux-x64' if cli else f'Alfred_{version}_amd64.AppImage')
    notice = directory / f'{product}-THIRD-PARTY.txt'
    fragment = directory / f'{product.lower()}-linux.json'
    inventory = directory / f'{product}-linux-SHA256SUMS.txt'
    assets = [binary, notice]
    for ext in ('deb', 'rpm'):
        files = list(directory.glob(f'*.{ext}'))
        matches = [p for p in files if p.name.lower().startswith(product.lower()) and
                   re.fullmatch(r'[a-zA-Z0-9_.+-]+', p.name) and
                   re.search(rf'[-_]{re.escape(version)}[-_]', p.name)]
        require(len(matches) == 1, f'expected one {product} {version} .{ext}')
        assets.extend(matches)
    require(all(p.is_file() and not p.is_symlink() and p.stat().st_size for p in assets), 'missing Linux asset')

    def sign(path):
        subprocess.run([os.environ['TAURI_SIGNER'], 'tauri', 'signer', 'sign', '--app-version', version, path],
                       check=True, stdout=subprocess.DEVNULL)

    def signed(path):
        if build:
            sign(path)
        return check_signature(path, public, tmp)

    if build:
        require(os.environ.get('GITHUB_REF') == f'refs/tags/{tag}' and os.environ.get('GITHUB_ACTIONS') == 'true',
                'Linux signing requires the release tag on Actions')
    # The AppImage already passed the protected AppImage signing job.
    signature = signed(binary) if cli else check_signature(binary, public, tmp)
    for path in assets[1:]:
        signed(path)
    sha = digest(binary)
    entry = {'url': f'{DOWNLOAD}/{tag}/{binary.name}', 'signature': signature}
    if cli:
        payload = tmp / 'butler-linux-manifest.txt'
        payload.write_bytes(f'butler-linux-x64\n{version}\n{sha}\n'.encode())
        if not build:
            field = json.loads(fragment.read_bytes())['manifest_signature']
            Path(str(payload) + '.sig').write_text(field, encoding='ascii')
        entry.update(version=version, sha256=sha, manifest_signature=signed(payload))
        installer = directory / 'install.sh'
        archive = directory / (binary.name + '.tar.gz')
        members = [binary, directory / (binary.name + '.sig'), notice]
        if build:
            installer.write_bytes(render(version, sha))
            with tarfile.open(archive, 'w:gz') as tar:
                for path in members:
                    info = tar.gettarinfo(str(path), arcname=path.name)
                    info.mode = 0o755 if path == binary else 0o644
                    with path.open('rb') as source:
                        tar.addfile(info, source)
        require(installer.read_bytes() == render(version, sha), 'install.sh differs from the pinned release')
        with tarfile.open(archive, 'r:gz') as tar:
            require(tar.getnames() == [p.name for p in members], 'unexpected tar contents')
            for path in members:
                info = tar.getmember(path.name)
                require(info.isfile() and info.size == path.stat().st_size and
                        (path != binary or info.mode == 0o755) and
                        tar.extractfile(info).read() == path.read_bytes(), f'tar mismatch: {path.name}')
        signed(installer)
        signed(archive)
        assets.extend([installer, archive])
    else:
        entry = {'version': version, 'platforms': {'linux-x86_64': entry}}
    if build:
        fragment.write_bytes((json.dumps(entry, indent=2) + '\n').encode())
    require(json.loads(fragment.read_bytes()) == entry, f'{fragment.name} differs from signed bytes')
    files = assets + [Path(str(p) + '.sig') for p in assets]
    sums = ''.join(f'{digest(p)}  {p.name}\n' for p in [*files, fragment]).encode()
    if build:
        inventory.write_bytes(sums)
    require(inventory.read_bytes() == sums, 'Linux checksums do not match')
    signed(inventory)
    for path in [*files, fragment, inventory, Path(str(inventory) + '.sig')]:
        print(path.name)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('action', choices=['build', 'verify'])
    parser.add_argument('--dir', type=Path, required=True)
    parser.add_argument('--product', choices=['Butler', 'Alfred'], required=True)
    parser.add_argument('--version', required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        release(args.dir.resolve(), args.product, args.version, args.action == 'build', Path(work))
