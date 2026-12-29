#!/usr/bin/env bash
# Run in a disposable checkout. Only the repository copy of an RPM is modified.
set -euo pipefail
kind=${1:?apt or rpm}
input=${2:?directory of signed release assets}
root=${3:?repository directory}
fpr=${4:?expected fingerprint}
tag=${5:?release tag}
[[ $tag =~ ^(alfred-)?v([0-9]+\.[0-9]+\.[0-9]+)$ ]]
version=${BASH_REMATCH[2]}
name=butler
if [[ $tag == alfred-* ]]; then name=alfred-butler; fi
case $kind in
    apt) ext=deb; arch=amd64 ;;
    rpm) ext=rpm; arch=x86_64 ;;
    *) exit 2 ;;
esac
# Refuse links before creating directories or overwriting any inherited file.
if [[ -e $root || -L $root ]]; then
    link=$(find "$root" -type l -print -quit)
    [[ -z $link ]] || { echo 'Repository contains a symbolic link' >&2; exit 1; }
fi
input=$(realpath -e "$input") # The package is copied after changing directory.
work=$(mktemp -d)
export GNUPGHOME=$work/gpg
cleanup() {
    gpgconf --homedir "$GNUPGHOME" --kill gpg-agent 2>/dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT
mkdir -m 700 "$GNUPGHOME"
printf '%s\n' "${REPO_GPG_KEY:?}" | gpg --batch --import
unset REPO_GPG_KEY
actual=$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1=="sec" {primary=1} $1=="fpr" && primary {print $10; primary=0}')
[[ $actual == "$fpr" ]] || { echo 'Wrong repository key' >&2; exit 1; }
# Keep the passphrase out of process arguments and RPM macros.
(umask 077; printf '%s\n' "${REPO_GPG_PASS:?}" > "$work/pass")
unset REPO_GPG_PASS
sign() {
    gpg --batch --yes --pinentry-mode loopback --passphrase-file "$work/pass" --local-user "$fpr" --digest-algo SHA256 "$@"
}
mkdir -p "$root/$kind/pool"
root=$(realpath "$root")
key=$root/butler-archive-keyring.asc
gpg --armor --export "$fpr" > "$key"
shopt -s nullglob
files=("$input"/*."$ext")
[[ ${#files[@]} == 1 ]]
file=${files[0]}
[[ -f $file && ! -L $file ]]
if [[ $kind == apt ]]; then
    if [[ $name == alfred-butler && ${file##*/} != "alfred-butler_${version}_amd64.deb" ]]; then
        echo "Expected alfred-butler_${version}_amd64.deb" >&2
        exit 1
    fi
    [[ $(dpkg-deb -f "$file" Package) == "$name" && $(dpkg-deb -f "$file" Architecture) == "$arch" ]]
    pkgver=$(dpkg-deb -f "$file" Version)
    [[ ${pkgver%-*} == "$version" ]]
else
    [[ $(rpm -qp --qf '%{NAME} %{ARCH} %{VERSION}' "$file") == "$name $arch $version" ]]
    pkgver=$(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$file")
    cp "$(dirname "$0")/butler.repo" "$root/butler.repo"
fi
[[ $pkgver =~ ^[0-9.]+(-[0-9]+)?$ ]]
cd "$root/$kind"
# Never sign an unverified pool inherited from a previous release.
old=(pool/*)
if (( ${#old[@]} )); then
    gpg --batch --verify SHA256SUMS.asc SHA256SUMS
    sha256sum --check --strict SHA256SUMS
    diff -u <(cut -c67- SHA256SUMS | sort) <(printf '%s\n' "${old[@]}" | sort)
fi
new=pool/$name-$pkgver.$arch.$ext
cp "$file" "$new"
if [[ $kind == rpm ]]; then
    rpmsign --define "_gpg_name $fpr" --define '__gpg /usr/bin/gpg' \
        --define "_gpg_sign_cmd_extra_args --batch --pinentry-mode loopback --passphrase-file $work/pass --digest-algo SHA256" --addsign "$new"
    rpmkeys --dbpath "$work/rpmdb" --import "$key"
    rpmkeys --dbpath "$work/rpmdb" --checksig --verbose "$new" | grep -i 'signature.*: OK'
fi
for pkg in butler alfred-butler; do
    versions=(pool/"$pkg"-[0-9]*."$arch"."$ext")
    if (( ${#versions[@]} > 3 )); then
        printf '%s\n' "${versions[@]}" | sort -Vr | tail -n +4 | xargs -r rm --
    fi
done
sha256sum pool/* > SHA256SUMS
sign --armor --detach-sign SHA256SUMS
if [[ $kind == apt ]]; then
    suite=dists/stable
    index=$suite/main/binary-amd64/Packages
    mkdir -p "$(dirname "$index")"
    apt-ftparchive packages pool > "$index"
    gzip -n -c "$index" > "$index.gz"
    rm -f "$suite"/{InRelease,Release,Release.gpg}
    apt-ftparchive -o APT::FTPArchive::Release::Suite=stable -o APT::FTPArchive::Release::Codename=stable \
        -o APT::FTPArchive::Release::Components=main -o APT::FTPArchive::Release::Architectures=amd64 \
        release "$suite" > "$work/Release"
    cp "$work/Release" "$suite/Release"
    sign --clearsign -o "$suite/InRelease" "$suite/Release"
    sign --armor --detach-sign -o "$suite/Release.gpg" "$suite/Release"
else
    createrepo_c --workers 1 .
    sign --armor --detach-sign repodata/repomd.xml
fi
(( $(du -sb "$root" | cut -f1) <= 900000000 )) || { echo 'Repository exceeds 900 MB' >&2; exit 1; }
