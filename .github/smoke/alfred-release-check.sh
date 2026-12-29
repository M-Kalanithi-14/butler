#!/bin/sh
# Checks on the RELEASE file of Alfred (SPEC-007 FR-10), on any Linux machine with binutils (objdump) and grep:
#   sh alfred-release-check.sh APPIMAGE [KEYFILE ...]
# The file is unpacked (no FUSE needed) and every file inside is looked at:
#  1. the highest GLIBC version that any ELF file needs is printed and must not be above GLIBC_2.35 (Ubuntu 22.04)
#  2. no test variable (BUTLER_ALFRED_*: they are compiled out of release builds, see main.rs), no path of the
#     build machine (/home/runner: the build maps it away with --remap-path-prefix), and the text of no test
#     public key (KEYFILE, one line each) may be in any file
# Exit code 0 only when all passed; a missing tool or an empty result is a failure, never a pass.
set -eu
export LC_ALL=C
max=2.35
die() { echo "FAIL: $*" >&2; exit 1; }

[ "$#" -ge 1 ] || die "usage: sh alfred-release-check.sh APPIMAGE [KEYFILE ...]"
command -v objdump >/dev/null 2>&1 || die "objdump is not installed: the glibc version cannot be checked"
[ -f "$1" ] || die "$1 is not a file"
ap=$(cd "$(dirname "$1")" && pwd)/$(basename "$1"); shift
[ -x "$ap" ] || die "$ap is not executable"
for k in "$@"; do
  [ -s "$k" ] || die "the key file $k is missing or empty"
  set -- "$@" "$(cd "$(dirname "$k")" && pwd)/$(basename "$k")"; shift   # absolute: the script changes folder below
  [ "$(tr -d '\r\n' < "$k" | wc -c)" -ge 40 ] || die "the key file $k holds less than 40 characters: too short to search for"
done
# Match the configured updater key that the isolated signing job uses for verification.
config=$(dirname "$0")/../../crates/butler-gui/src-tauri/tauri.conf.json
pubkey=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["plugins"]["updater"]["pubkey"])' "$config")
[ -n "$pubkey" ] || die "empty updater key"
work=$(mktemp -d); cd "$work"
"$ap" --appimage-extract > /dev/null || die "the file could not be unpacked"
[ -d squashfs-root/usr/bin ] || die "the unpacked file has no usr/bin"
[ -n "$(find squashfs-root -type f -name Alfred-THIRD-PARTY.txt -size +0c -print -quit)" ] || die "Alfred licence notices missing"
grep -aFq -- "$pubkey" squashfs-root/usr/bin/butler-desktop || die "Alfred does not contain the configured updater key"
echo "size: $(stat -c %s "$ap") bytes, unpacked: $(du -sh squashfs-root | cut -f1), $(find squashfs-root -type f | wc -l) files"

# 1. glibc: every ELF file (by its first four bytes, not by name)
find squashfs-root -type f -exec sh -c '
  for f; do
    if [ "$(head -c 4 "$f" | od -An -tx1 | tr -d " \n")" = 7f454c46 ]; then echo "$f"; fi
  done' sh {} + > elf.list
n=$(wc -l < elf.list)
[ "$n" -gt 0 ] || die "no ELF file found inside"
: > perfile.txt; : > cxx.txt
while IFS= read -r f; do
  if ! objdump -T "$f" > dyn.txt 2> err.txt; then
    if grep -q 'not a dynamic object' err.txt; then continue; fi
    die "objdump failed on $f: $(head -n 1 err.txt)"
  fi
  m=$(grep -o 'GLIBC_[0-9][0-9.]*' dyn.txt | sort -uV | tail -n 1)
  if [ -n "$m" ]; then echo "$m $f" >> perfile.txt; fi
  grep -o 'GLIBCXX_[0-9][0-9.]*' dyn.txt >> cxx.txt || true
done < elf.list
[ -s perfile.txt ] || die "no GLIBC version found in any of the $n ELF files (objdump prints nothing?)"
top=$(sort -k1,1V perfile.txt | tail -n 1)
topver=${top%% *}; topfile=${top#* }
echo "highest GLIBC needed by the $n ELF files inside: $topver (by $topfile)"
echo "highest GLIBCXX needed: $(sort -uV cxx.txt | tail -n 1)"
[ "$(printf '%s\n%s\n' "$topver" "GLIBC_$max" | sort -V | tail -n 1)" = "GLIBC_$max" ] \
  || die "the file needs $topver, more than GLIBC_$max (the glibc of Ubuntu 22.04)"
echo "glibc: OK (not above GLIBC_$max)"

# 2. texts that must not be in any file
bad=0
hunt() { # label text
  rc=0
  grep -rlaF -e "$2" squashfs-root > hits.txt 2> gerr.txt || rc=$?
  [ "$rc" -le 1 ] || die "grep failed: $(head -n 1 gerr.txt)"
  if [ "$rc" -eq 0 ]; then
    bad=1
    echo "FAIL: $1 is in the release file:" >&2
    head -n 10 hits.txt | while IFS= read -r h; do
      echo "  $h" >&2
      grep -aoh "[ -~]*$(printf '%s' "$2" | cut -c1-40)[ -~]*" "$h" 2>/dev/null | head -n 3 | cut -c1-200 | sed 's/^/    /' >&2 || true
    done
  else
    echo "not found: $1"
  fi
}
hunt "a test variable (BUTLER_ALFRED_...)" "BUTLER_ALFRED_"
hunt "a path of the build machine (/home/runner)" "/home/runner"
for k in "$@"; do hunt "the text of the test key $(basename "$k")" "$(tr -d '\r\n' < "$k")"; done
[ "$bad" -eq 0 ] || die "see above"

echo "not inside the file (taken from the system):"
LD_LIBRARY_PATH=squashfs-root/usr/lib ldd squashfs-root/usr/bin/butler-desktop | grep -v squashfs-root | sed 's/ (0x.*//'
echo "PASS: release file checks"
