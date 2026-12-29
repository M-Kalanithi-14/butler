#!/usr/bin/env bash
# Render just the signed release tag's AUR package in a disposable checkout.
set -euo pipefail
set +x
export -n AUR_SSH_KEY
release=${1:?directory of signed release assets}
tag=${GITHUB_REF_NAME:?release tag}
if [[ ! $tag =~ ^(alfred-)?v([0-9]+\.[0-9]+\.[0-9]+)$ ]]; then
    echo 'Expected a vX.Y.Z or alfred-vX.Y.Z release tag' >&2
    exit 1
fi
version=${BASH_REMATCH[2]}
if [[ $tag == alfred-* ]]; then
    pkg=alfred-butler-bin
    file="alfred-butler_${version}_amd64.deb"
else
    pkg=butler-bin
    file="butler-${version}-linux-x64.tar.gz"
fi
if [[ ! -f $release/$file || ! -s $release/$file || -L $release/$file ]]; then
    echo "Missing or invalid release asset: $file" >&2
    exit 1
fi

if [[ $pkg == alfred-butler-bin ]]; then
    [[ $(dpkg-deb -f "$release/$file" Package) == alfred-butler ]] || {
        echo "Expected Package: alfred-butler in $file" >&2
        exit 1
    }
fi

dir=.github/linux/aur/$pkg
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sha=$(sha256sum < "$release/$file" | cut -d' ' -f1)
sed -e "s/^pkgver=.*/pkgver=$version/" -e "s/^sha256sums=.*/sha256sums=('$sha')/" \
    "$dir/PKGBUILD" > "$work/PKGBUILD"

# makepkg sources the PKGBUILD. Give it only that file, as an unprivileged user.
docker run --rm -i --network=none --user nobody --workdir /tmp -e HOME=/tmp \
    archlinux:latest bash -ec 'cat > PKGBUILD; makepkg --printsrcinfo' \
    < "$work/PKGBUILD" > "$work/.SRCINFO"
grep -Fxq "pkgname = $pkg" "$work/.SRCINFO"
grep -Fq "source = https://github.com/M-Kalanithi-14/butler/releases/download/$tag/$file" "$work/.SRCINFO"
grep -Fq "sha256sums = $sha" "$work/.SRCINFO"
cp "$work/PKGBUILD" "$work/.SRCINFO" "$dir/"
cat "$work/.SRCINFO"

if [[ -z "${AUR_SSH_KEY:-}" ]]; then
    echo 'Skipped AUR push: AUR_SSH_KEY is not set.'
    exit 0
fi
if [[ ${GITHUB_ACTIONS:-} != true || ${GITHUB_REF:-} != "refs/tags/$tag" ]]; then
    echo 'Only a release tag on GitHub Actions may push to AUR' >&2
    exit 1
fi

(umask 077; printf '%s\n' "$AUR_SSH_KEY" > "$work/key")
unset AUR_SSH_KEY
# Ed25519 fingerprint published at https://aur.archlinux.org/ under Submitting Packages.
echo 'aur.archlinux.org ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEuBKrPzbawxA/k2g6NcyV5jmqwJ2s+zpgZGZ7tpLIcN' > "$work/known_hosts"
export AUR_WORK=$work
# shellcheck disable=SC2016 # Git's shell expands AUR_WORK when it runs SSH.
export GIT_SSH_COMMAND='ssh -F /dev/null -o BatchMode=yes -o IdentitiesOnly=yes -i "$AUR_WORK/key" -o StrictHostKeyChecking=yes -o GlobalKnownHostsFile=/dev/null -o UserKnownHostsFile="$AUR_WORK/known_hosts"'
git clone --no-checkout "ssh://aur@aur.archlinux.org/$pkg.git" "$work/aur"
# Keep existing AUR files in the index without checking out remote paths or symlinks.
if git -C "$work/aur" rev-parse --verify -q HEAD >/dev/null; then
    git -C "$work/aur" read-tree HEAD
fi
cp "$work/PKGBUILD" "$work/.SRCINFO" "$work/aur/"
git -C "$work/aur" add -- PKGBUILD .SRCINFO
if git -C "$work/aur" diff --cached --quiet; then
    echo "$pkg is already up to date."
    exit 0
fi
git -C "$work/aur" -c user.name='Butler release' -c user.email='74541319+M-Kalanithi-14@users.noreply.github.com' \
    commit -m "Update $pkg to $version"
git -C "$work/aur" push origin HEAD:refs/heads/master
