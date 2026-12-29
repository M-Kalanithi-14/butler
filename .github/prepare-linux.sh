#!/usr/bin/env bash
# Run before the signing step, without access to the release key.
set -euo pipefail
mkdir candidate
if [[ $GITHUB_REF_NAME == v* ]]; then
  product=Butler
  version=${GITHUB_REF_NAME#v}
  [[ $(sha256sum < tested/butler-x86_64-linux-musl | cut -d' ' -f1) == "$EXPECTED" ]]
  cp tested/butler-x86_64-linux-musl "candidate/butler-$version-linux-x64"
else
  product=Alfred
  version=${GITHUB_REF_NAME#alfred-v}
  cp tested/*.AppImage tested/*.AppImage.sig candidate/
fi
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
cmp "tested/$product-THIRD-PARTY.txt" "packages/$product-THIRD-PARTY.txt"
cp packages/*.deb packages/*.rpm packages/*.txt candidate/
{
  echo "PRODUCT=$product"
  echo "VERSION=$version"
} >> "$GITHUB_ENV"
sudo apt-get update -q
sudo apt-get install -y minisign shellcheck
f="$RUNNER_TEMP/cargo-tauri.tgz"
curl -fsSL --retry 3 -o "$f" https://github.com/tauri-apps/tauri/releases/download/tauri-cli-v2.13.1/cargo-tauri-x86_64-unknown-linux-gnu.tgz
echo "a7ce5f42f83c7c6d943b64497969a36d496ca7a10f5be1c4e231e4c29684a245  $f" | sha256sum -c -
tar -xzf "$f" -C "$RUNNER_TEMP" cargo-tauri
