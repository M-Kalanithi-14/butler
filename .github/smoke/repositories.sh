#!/usr/bin/env bash
# Run from the checkout, in an isolated runner or container. No release secrets.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export GNUPGHOME=$work/keys REPO_GPG_PASS=temporary
mkdir -m 700 "$GNUPGHOME"
gpg --batch --pinentry-mode loopback --passphrase-fd 0 --quick-gen-key 'Repository test <test@example.invalid>' rsa2048 sign 1d <<< "$REPO_GPG_PASS"
fpr=$(gpg --with-colons --list-secret-keys | awk -F: '$1=="fpr" {print $10}')
REPO_GPG_KEY=$(gpg --batch --pinentry-mode loopback --passphrase-fd 0 --armor --export-secret-keys "$fpr" <<< "$REPO_GPG_PASS")
export REPO_GPG_KEY
repo=$work/repo
mkdir -p "$work/deb/DEBIAN" "$work/input"
for n in 1 10 3 2; do
    version=1.0.$n
    cat > "$work/deb/DEBIAN/control" <<EOF
Package: butler
Version: $version-1
Architecture: amd64
Maintainer: Test <test@example.invalid>
Description: fixture
EOF
    dpkg-deb -b "$work/deb" "$work/input/test.deb"
    cat > "$work/test.spec" <<EOF
Name: butler
Version: $version
Release: 1
Summary: fixture
License: MIT
%description
fixture
%files
EOF
    rpmbuild --quiet --define "_topdir $work/build" -bb "$work/test.spec"
    cp "$work/build/RPMS/x86_64/butler-$version-1.x86_64.rpm" "$work/input/test.rpm"
    for kind in apt rpm; do
        bash .github/linux/repo/build.sh "$kind" "$work/input" "$repo" "$fpr" "v$version"
    done
done
for kind in apt rpm; do
    files=("$repo/$kind/pool/"*)
    [[ ${#files[@]} == 3 && ${files[*]} != *1.0.1-1* && ${files[*]} == *1.0.10-1* ]]
done
suite=$repo/apt/dists/stable
gpg --verify "$suite/InRelease"
gpg --verify "$suite/Release.gpg" "$suite/Release"
gpg --verify "$repo/rpm/repodata/repomd.xml.asc" "$repo/rpm/repodata/repomd.xml"
[[ $(grep -c '^Package: butler$' "$suite/main/binary-amd64/Packages") == 3 ]]
if bash .github/linux/repo/build.sh apt "$work/input" "$repo" BAD v1.0.2; then exit 1; fi
truncate -s 900000001 "$repo/oversize"
if bash .github/linux/repo/build.sh apt "$work/input" "$repo" "$fpr" v1.0.2; then exit 1; fi
echo 'Repository signatures, retention, fingerprint and size checks passed'
