"""Build and check release notices. Run from any directory with Python 3.11+."""
import argparse
import hashlib
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
PROGRAMS = {"Butler": ROOT, "Alfred": ROOT / "crates/butler-gui/src-tauri"}
VERSION = "0.9.3"
DIGESTS = {
    "win32": ("x86_64-pc-windows-msvc", "9e2942533ef1c592c4a70bdb384cae1550a3f5fc9ae40379b6662e3d2f16fe02"),
    "linux": ("x86_64-unknown-linux-musl", "3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4"),
}


def download(folder):
    target, digest = DIGESTS[sys.platform]
    name = f"cargo-about-{VERSION}-{target}"
    url = f"https://github.com/EmbarkStudios/cargo-about/releases/download/{VERSION}/{name}.tar.gz"
    with urllib.request.urlopen(url, timeout=90) as response:
        data = response.read()
    if hashlib.sha256(data).hexdigest() != digest:
        sys.exit("cargo-about download checksum mismatch")
    exe = folder / ("cargo-about.exe" if os.name == "nt" else "cargo-about")
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        exe.write_bytes(archive.extractfile(f"{name}/{exe.name}").read())
    exe.chmod(0o755)
    os.environ["PATH"] = str(folder) + os.pathsep + os.environ["PATH"]


def config(path):
    return tomllib.loads(path.read_text(encoding="utf-8"))


# Cargo resolves some optional dependencies into Cargo.lock without enabling
# them. cargo-about only visits the active graph. Review these individually;
# never silently accept a new omission or infer a licence from a crate name.
OPTIONAL = {
    **dict.fromkeys(("borsh", "euclid", "getrandom", "proc-macro-crate", "toml_edit", "wasi"),
                    ("MIT", "LICENSE-MIT")),
    **dict.fromkeys(("windows-sys", "windows-targets", "windows_aarch64_gnullvm",
                     "windows_aarch64_msvc", "windows_i686_gnu", "windows_i686_gnullvm",
                     "windows_i686_msvc", "windows_x86_64_gnu", "windows_x86_64_gnullvm",
                     "windows_x86_64_msvc"), ("MIT", "license-mit")),
    "borsh-derive": ("Apache-2.0", "LICENSE-APACHE"),
    "ring": ("Apache-2.0 AND ISC", "LICENSE"),
    "jiff-static": ("MIT", "LICENSE-MIT"),
    "libappindicator": ("MIT", "LICENSE-MIT"),
    "libappindicator-sys": ("Apache-2.0", None),
    "libloading": ("ISC", "LICENSE"),
    "objc2-io-surface": ("Apache-2.0", None),
    "tray-icon": ("MIT", "LICENSE-MIT"),
}


def supplement(package, allowed):
    name, version = package["name"], package["version"]
    checksum = package.get("checksum")
    if not checksum:
        sys.exit(f"Cannot supplement {name} {version}: missing Cargo.lock checksum (path or git dependency)")
    if name not in OPTIONAL:
        sys.exit(f"No licence notice for {name} {version}")
    license_id, filename = OPTIONAL[name]
    stem = f"{name}-{version}"
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
    for path in cache.glob(f"*/{stem}.crate"):
        data = path.read_bytes()
        if hashlib.sha256(data).hexdigest() == checksum:
            break
    else:
        # A fresh runner's cargo fetch can skip disabled optional dependencies.
        url = f"https://static.crates.io/crates/{name}/{stem}.crate"
        with urllib.request.urlopen(url, timeout=90) as response:
            data = response.read()
        if hashlib.sha256(data).hexdigest() != checksum:
            sys.exit(f"Locked crate checksum mismatch: {stem}")
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        def read(file):
            return archive.extractfile(f"{stem}/{file}").read().decode("utf-8")
        expression = tomllib.loads(read("Cargo.toml"))["package"]["license"]
        if not set(license_id.split(" AND ")) <= allowed or license_id not in expression.split(" OR "):
            sys.exit(f"Unaccepted licence for {stem}: {expression}")
        # The two Apache-2.0 crates do not ship a licence file.
        text = read(filename) if filename else (ROOT / "LICENSE-APACHE").read_text(encoding="utf-8")
        if name == "ring":
            for file in ("LICENSE-BoringSSL", "LICENSE-other-bits", "src/polyfill/once_cell/LICENSE-APACHE",
                         "src/polyfill/once_cell/LICENSE-MIT"):
                text += f"\n{file}\n{read(file)}\n"
    return f"\n{license_id}\nCrate: {name} {version}\n\n{text}\n"


def generate(product, allowed):
    folder = PROGRAMS[product]
    packages = config(folder / "Cargo.lock")["package"]
    locked = {(p["name"], p["version"]): p for p in packages}
    manifest = str(folder / "Cargo.toml")
    subprocess.run(["cargo", "fetch", "--locked", "--manifest-path", manifest], check=True)
    args = ["cargo", "about", "generate", "--locked", "--workspace", "--fail",
            "--manifest-path", manifest, "--config", "about.toml", "about.hbs"]
    with tempfile.TemporaryDirectory() as tmp:
        raw = Path(tmp) / "notices.txt"
        subprocess.run([*args, "--output-file", raw], check=True)
        text = raw.read_text(encoding="utf-8")

    def listed():
        return set(re.findall(r"^Crate: (\S+) (\S+)$", text, re.MULTILINE))
    for key in sorted(locked.keys() - listed()):
        text += supplement(locked[key], allowed)
    if listed() != locked.keys() or len(locked) != len(packages):
        sys.exit(f"{product}: notice list differs from Cargo.lock")
    if re.search(r"(?i)(?:\b[a-z]:[\\/]|/(?:home|Users)/|file:///)", text) or str(ROOT) in text:
        sys.exit(f"{product}: local path in notices")
    output = folder / f"{product}-THIRD-PARTY.txt"
    output.write_text(text, encoding="utf-8", newline="\n")
    print(f"{output.name}: {len(locked)} locked crates, {output.stat().st_size} bytes")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--download", action="store_true", help="use a checksum-pinned cargo-about binary")
    parser.add_argument("products", nargs="+", choices=PROGRAMS)
    args = parser.parse_args()
    os.chdir(ROOT)
    allowed = set(config(ROOT / "deny.toml")["licenses"]["allow"])
    if allowed != set(config(ROOT / "about.toml")["accepted"]):
        sys.exit("about.toml accepted must match deny.toml licenses.allow")
    with tempfile.TemporaryDirectory() as tmp:
        if args.download:
            download(Path(tmp))
        if subprocess.check_output(["cargo", "about", "--version"], text=True).strip() != f"cargo-about {VERSION}":
            sys.exit(f"Use cargo-about {VERSION}")
        for product in args.products:
            generate(product, allowed)


if __name__ == "__main__":
    main()
