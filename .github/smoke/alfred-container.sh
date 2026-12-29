#!/bin/sh
# Runs the Alfred AppImage smoke test (alfred-appimage.sh distro) on a clean system, as a normal user.
# Call it as root in a throw-away container or machine of Ubuntu, Debian or Fedora (it installs packages):
#   sh alfred-container.sh <folder with the test-build AppImage> <out folder> [<folder with the release AppImage>]
# The scripts of this folder must stay together. Containers have no FUSE, so the AppImage is started with
# extract-and-run; the first, direct start only records the message that a user would see without FUSE.
# With the third argument the RELEASE file is started too, on the project that the test build made (no test hook).
# Exit code: that of the test; the pictures and logs are in <out folder>.
set -eu
[ "$#" -eq 2 ] || [ "$#" -eq 3 ] || { echo "usage: sh alfred-container.sh <AppImage folder> <out folder> [<release folder>]" >&2; exit 2; }
[ "$(id -u)" -eq 0 ] || { echo "run this as root in a throw-away container or machine" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
src=$(cd "$1" && pwd)
mkdir -p "$2"; out=$(cd "$2" && pwd)
rel=""
if [ "$#" -eq 3 ]; then
  set -- "$(cd "$3" && pwd)"/*.AppImage
  [ "$#" -eq 1 ] && [ -e "$1" ] || { echo "expected exactly one .AppImage in the release folder" >&2; exit 2; }
  rel=$1
fi
set -- "$src"/*.AppImage
[ "$#" -eq 1 ] && [ -e "$1" ] || { echo "expected exactly one .AppImage in $src" >&2; exit 2; }
ap=$1

. /etc/os-release
echo "system: $PRETTY_NAME, $(ldd --version | head -n 1)"
case "$ID" in
  ubuntu|debian)
    export DEBIAN_FRONTEND=noninteractive
    apt-get -o Acquire::Retries=3 update -q >/dev/null
    apt-get -o Acquire::Retries=3 install -y -q xvfb xdotool imagemagick scrot tesseract-ocr tesseract-ocr-eng fonts-dejavu-core \
      libgl1 libegl1 libgles2 libgpg-error0 libgbm1 libgl1-mesa-dri ca-certificates procps >/dev/null ;;
  fedora)
    dnf install -y -q --setopt=retries=3 xorg-x11-server-Xvfb xdotool ImageMagick scrot tesseract tesseract-langpack-eng dejavu-sans-fonts \
      mesa-libGL mesa-libEGL libglvnd-gles libgpg-error mesa-libgbm mesa-dri-drivers procps-ng >/dev/null ;;
  *) echo "system not supported by this script: $ID" >&2; exit 2 ;;
esac
for t in Xvfb xdotool pgrep pkill identify tesseract; do
  command -v "$t" >/dev/null || { echo "the tool $t is missing after the installation" >&2; exit 2; }
done
command -v import >/dev/null || command -v scrot >/dev/null || { echo "neither import nor scrot is installed" >&2; exit 2; }

# Alfred starts a D-Bus client (single-instance); the package test of T-8 found that it needs /etc/machine-id.
# Run 51631204700 was green without a D-Bus session, so no daemon is started here.
if [ ! -s /etc/machine-id ]; then tr -d - < /proc/sys/kernel/random/uuid > /etc/machine-id; fi
id tester >/dev/null 2>&1 || useradd -m -u 1500 tester
owner=$(stat -c %u:%g "$out")
work=/home/tester/smoke
rm -rf "$work"; mkdir -p "$work"
cp "$ap" "$here/alfred-appimage.sh" "$work/"
chmod +x "$work"/*
chown -R tester "$work" "$out"
set +e
setpriv --reuid=1500 --regid=1500 --init-groups env HOME=/home/tester \
  sh "$work/alfred-appimage.sh" distro "$work/$(basename "$ap")" "$out"
code=$?
if [ "$code" -eq 0 ] && [ -n "$rel" ]; then
  # the release file, as a user would have it, on the project that the test build made; the Xvfb of the first run is stopped
  pkill Xvfb; sleep 1; rm -f /tmp/.X99-lock /tmp/.X11-unix/X99
  cp "$rel" "$work/"
  chmod +x "$work"/*
  chown -R tester "$work"
  setpriv --reuid=1500 --regid=1500 --init-groups env HOME=/home/tester APPIMAGE_EXTRACT_AND_RUN=1 \
    sh "$work/alfred-appimage.sh" release "$work/$(basename "$rel")" "$out/home/project" "$out/release"
  code=$?
fi
echo "$code" > "$out/exit-code"
chmod -R a+rX "$out"
chown -R "$owner" "$out"
exit "$code"
