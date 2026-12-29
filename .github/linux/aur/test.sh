#!/usr/bin/env bash
# Run from the project root on Linux with Docker, ar and dpkg-deb. Use only test files.
set -euo pipefail
unset AUR_SSH_KEY
umask 022 # Match the system directories that the fixture packages install into.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{.github/linux,.github/smoke,release}
cp -R .github/linux/aur "$work/.github/linux/"
cp .github/smoke/aur-update.sh "$work/.github/smoke/"
cd "$work"

cli=butler-1.3.0-linux-x64
deb=alfred-butler_1.4.0_amd64.deb
cp /bin/true "$cli"
echo notice > Butler-THIRD-PARTY.txt
tar -czf "release/$cli.tar.gz" "$cli" Butler-THIRD-PARTY.txt
mkdir -p app/{DEBIAN,etc,usr/bin,usr/share/applications}
printf 'Package: alfred-butler\nVersion: 1.4.0\nArchitecture: amd64\nMaintainer: Test <test@example.invalid>\nDescription: Test\n' > app/DEBIAN/control
cp /bin/true app/usr/bin/butler-desktop
touch app/usr/share/applications/alfred-butler.desktop app/etc/aur-test
printf '2.0\n' > debian-binary
tar -czf control.tar.gz -C app/DEBIAN ./control
tar -czf data.tar.gz -C app ./usr ./etc
ar rcs "release/$deb" debian-binary control.tar.gz data.tar.gz

update() { GITHUB_REF_NAME=$1 bash .github/smoke/aur-update.sh release; }
if update v1.3.0-rc1 || update v1.3.1; then
    echo 'Accepted a pre-release tag or a missing release file' >&2
    exit 1
fi
cp .github/linux/aur/butler-bin/PKGBUILD original
update alfred-v1.4.0 > log
cmp original .github/linux/aur/butler-bin/PKGBUILD
grep -Fx 'pkgname = alfred-butler-bin' log
grep -F AUR_SSH_KEY log
cp "release/$deb" .github/linux/aur/alfred-butler-bin/
update v1.3.0 > log
grep -Fx 'pkgname = butler-bin' log
grep -F AUR_SSH_KEY log
cp "release/$cli.tar.gz" .github/linux/aur/butler-bin/

docker run --rm -i -v "$work:/input:ro" archlinux:latest bash -eu <<'ARCH'
pacman -Syu --needed --noconfirm --noprogressbar sudo fakeroot binutils debugedit diffutils >/dev/null
useradd -m builder
echo 'builder ALL=(root) NOPASSWD: /usr/bin/pacman' > /etc/sudoers.d/builder
cp -R /input/.github/linux/aur/*-bin /home/builder/
chown -R builder:builder /home/builder
runuser -u builder -- bash -eu <<'BUILD'
for dir in "$HOME"/*-bin; do
    cd "$dir"
    makepkg --printsrcinfo | cmp - .SRCINFO
    for file in *.deb *.tar.gz; do
        [[ -f $file ]] || continue
        cp "$file" original
        echo changed >> "$file"
        if makepkg --verifysource >log 2>&1; then exit 1; fi
        grep -F 'FAILED' log
        mv original "$file"
    done
    makepkg -si --noconfirm --noprogressbar >/dev/null
done
BUILD
cmp /input/butler-1.3.0-linux-x64 /usr/bin/butler
cmp /input/app/usr/bin/butler-desktop /usr/bin/butler-desktop
test -f /usr/share/applications/alfred-butler.desktop
test ! -e /etc/aur-test
ARCH
