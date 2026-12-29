#!/bin/sh
# SPEC-007 T-2: the permanent smoke check of the package case of `butler update`, in a Debian or Fedora container, as root.
# Usage: linux-update-package-case.sh deb|rpm   (run in the repository folder, rust installed)
set -eu
kind=$1
cargo build -p butler-cli --features test-hooks
src=$PWD/target/debug/butler
t() { # t EXE HINT
  BUTLER_PACKAGED_EXE=$1 BUTLER_PACKAGED_HINT=$2 \
    cargo test -p butler-cli --features test-hooks --test update a_packaged_copy -- --nocapture
}
work=$(mktemp -d)
if [ "$kind" = deb ]; then
  mkdir -p "$work/p/DEBIAN" "$work/p/usr/bin"
  cp "$src" "$work/p/usr/bin/butler"
  printf 'Package: butler-test\nVersion: 1\nArchitecture: amd64\nMaintainer: test <t@example.invalid>\nDescription: test\n' >"$work/p/DEBIAN/control"
  dpkg-deb --build "$work/p" "$work/b.deb"
  dpkg -i "$work/b.deb"
  hint="apt install"
else
  mkdir -p "$work/rpmbuild/SOURCES"
  cp "$src" "$work/rpmbuild/SOURCES/butler"
  cat >"$work/b.spec" <<'SPEC'
Name: butler-test
Version: 1
Release: 1
Summary: test
License: MIT
AutoReqProv: no
%global debug_package %{nil}
%global __os_install_post %{nil}
%description
test
%install
mkdir -p %{buildroot}/usr/bin
cp %{_sourcedir}/butler %{buildroot}/usr/bin/butler
%files
/usr/bin/butler
SPEC
  rpmbuild --define "_topdir $work/rpmbuild" -bb "$work/b.spec"
  rpm -i --nosignature "$work"/rpmbuild/RPMS/*/butler-test-1-1.*.rpm
  hint="dnf upgrade"
fi
rpm -qf /usr/bin/butler 2>/dev/null || dpkg -S /usr/bin/butler
# 1. named by dpkg / rpm: told the command, nothing replaced (as root, who could replace it)
t /usr/bin/butler "$hint"
# 1b. HOME=/ and TMPDIR=/usr must not make /usr/bin "own" files: still told the command, file unchanged
(BUTLER_PACKAGED_HOME=/ BUTLER_PACKAGED_TMPDIR=/usr; export BUTLER_PACKAGED_HOME BUTLER_PACKAGED_TMPDIR; t /usr/bin/butler "$hint")
# 2. a copy in /usr/local/bin that no package owns: not a package copy
cp "$src" /usr/local/bin/butler
t /usr/local/bin/butler none
# 3. a path that dpkg -S would read as a pattern cannot be asked about: below /usr it counts as managed (safe side)
cp "$src" "/usr/bin/but*ler"
t "/usr/bin/but*ler" "managed by the system"
# 4. neither tool installed: only /usr/bin counts as the system's (the tools are put aside for the test)
hidden=""
for tool in dpkg rpm; do
  for d in /usr/bin /bin; do
    if [ -f "$d/$tool" ] && [ ! -L "$d/$tool" ]; then mv "$d/$tool" "$d/$tool.off"; hidden="$hidden $d/$tool"; fi
  done
done
cp "$src" /usr/bin/butler-loose
t /usr/bin/butler-loose "managed by the system"
cp "$src" /usr/local/bin/butler-loose
t /usr/local/bin/butler-loose none
for f in $hidden; do mv "$f.off" "$f"; done
