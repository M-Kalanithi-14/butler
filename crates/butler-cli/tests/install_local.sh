#!/bin/sh
# Offline smoke test for hosts without the Linux Rust test harness.
set -eu
CDPATH='' cd "$(dirname "$0")/../../.."
root=$(mktemp -d "$PWD/.install-local.XXXXXX")
trap 'rm -rf "$root"' EXIT
export HOME="$root/home" TMPDIR="$root" SHELL=/bin/zsh
mkdir "$HOME"
dir="$HOME/custom bin"
printf 'alias a=b' >"$root/original"
cp "$root/original" "$HOME/.zshrc"
# Replace the network function entirely; only a local fixture can be copied.
prepare() {
    hash=$(sha256sum <"$root/file")
    sed -e 's/^dl() .*/dl() { cp "$TMPDIR\/file" "$2"; }/' \
        -e 's/^    case $(uname -s) in/    case Linux in/' \
        -e 's/^    case $(uname -m) in/    case x86_64 in/' \
        -e 's/@BUTLER_VERSION@/1.2.3/' -e "s/@BUTLER_SHA256@/${hash%% *}/" install.sh >"$root/test.sh"
    if grep -q 'curl -fsL ' "$root/test.sh"; then exit 1; fi
}
run() { sh "$root/test.sh" --dir "$dir" --force "$@"; }
printf '%s\n' '#!/bin/sh' 'test "${0##*/}" = butler && test "$1" = --version' >"$root/file"
prepare
if run --version 1.0.0 >"$root/log" 2>&1; then exit 1; fi
grep -q 'No pinned checksum' "$root/log"
[ ! -e "$dir" ]
echo 'PASS: refused unpinned version before creating prefix'
cp "$root/file" "$root/good"
printf 'bad\n' >"$root/file"
if run >"$root/log" 2>&1; then exit 1; fi
grep -q 'does not match' "$root/log"
[ ! -e "$dir" ]
echo 'PASS: checksum mismatch left no prefix'
cp "$root/good" "$root/file"
run --version 1.2.3 >"$root/log"
cmp "$root/good" "$dir/butler"
grep -q '# butler-install' "$HOME/.zshrc"
echo 'PASS: pinned version checked at final path'
printf '#!/bin/sh\nexit 1\n' >"$root/file"
prepare
if run >"$root/log" 2>&1; then exit 1; fi
grep -q 'does not run' "$root/log"
cmp "$root/good" "$dir/butler"
[ -f "$dir/.butler-install-sh" ]
echo 'PASS: failed update restored prior file and marker'
printf '#!/bin/sh\n: >"$HOME/ran"\n' >"$dir/butler"
sh "$root/test.sh" --dir "$dir" --uninstall >"$root/log"
[ ! -e "$HOME/ran" ] && [ ! -e "$dir/butler" ] || exit 1
cmp "$root/original" "$HOME/.zshrc"
echo 'PASS: no ownership execution; restored unterminated start file'
# Simulate a short write inside addline, without filling a real disk.
cp "$root/good" "$root/file"
prepare
sed '/^    printf .*"\$LINE" >>/i\    printf() { command printf "%.8s" "$2"; unset -f printf; return 1; }' "$root/test.sh" >"$root/short.sh"
sh "$root/short.sh" --dir "$dir" --force >"$root/log"
grep -q 'not all of the line arrived' "$root/log"
cmp "$root/original" "$HOME/.zshrc"
echo 'PASS: partial append restored original bytes'
# Fail only the read-back, after a successful append.
sed 's/APPENDED=$(dd /APPENDED=$(false /' "$root/test.sh" >"$root/unreadable.sh"
sh "$root/unreadable.sh" --dir "$dir" --force >"$root/log"
grep -q 'the line may already be in the file' "$root/log"
if grep -q 'Add this line to it yourself' "$root/log"; then exit 1; fi
[ "$(grep -c '# butler-install' "$HOME/.zshrc")" -eq 1 ]
echo 'PASS: failed read-back warns against duplicate PATH line'
