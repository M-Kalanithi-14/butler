#!/usr/bin/env bash
# Tauri CLI 2.13.1 / tauri-bundler 2.11.1. Run before and after each build.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
d="${XDG_CACHE_HOME:?}/tauri"
plugin='linuxdeploy-plugin-appimage.AppImage'
linuxdeploy='linuxdeploy-07333c6-x86_64'
if [[ $1 == prepare ]]; then
  mkdir -p "$d/$linuxdeploy" "$d/linuxdeploy-plugin-appimage-x86_64"
  base=https://github.com/tauri-apps/binary-releases/releases/download
  curl -fsSL --retry 3 -o "$d/AppRun-x86_64" "$base/apprun-old/AppRun-x86_64"
  curl -fsSL --retry 3 -o "$d/$linuxdeploy/$linuxdeploy.AppImage" "$base/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage"
  cp "$src/$plugin" "$d/linuxdeploy-plugin-appimage-x86_64/$plugin"
  cp "$src/runtime-x86_64" "${LDAI_RUNTIME_FILE:?}"
else
  [[ $1 == check ]]
fi
cd "$d"
sha256sum --strict -c - <<EOF
f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f  AppRun-x86_64
36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62  $linuxdeploy/$linuxdeploy.AppImage
31e9f25d8f6169cd27cf443facf36232f95a47dd890b007adcda375cacc1b098  linuxdeploy-plugin-appimage-x86_64/$plugin
617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46  ${LDAI_RUNTIME_FILE:?}
EOF
if [[ $1 == prepare ]]; then
  chmod +x AppRun-x86_64 "$linuxdeploy/$linuxdeploy.AppImage" "linuxdeploy-plugin-appimage-x86_64/$plugin"
fi
