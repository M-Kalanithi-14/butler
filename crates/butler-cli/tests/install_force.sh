#!/bin/sh
# No downloads, real home or PATH changes.
set -eu
CDPATH='' cd "$(dirname "$0")/../../.."
root=$(mktemp -d "$PWD/.install-test.XXXXXX")
trap 'rm -rf "$root"' EXIT
export HOME="$root/ho me" TMPDIR="$root"
dir="$HOME/my bin"
mkdir -p "$dir" "$HOME/.local/bin"
printf 'keep\n' >"$HOME/.local/bin/butler"
printf 'alias a=b\n\n' >"$root/original"
cat "$root/original" >"$HOME/.bashrc"
printf 'export PATH="%s:$PATH" # butler-install\n' "$dir" >>"$HOME/.bashrc"
cp "$HOME/.bashrc" "$root/before"
: >"$dir/.butler-install-sh"
printf '#!/bin/sh\n: >"$HOME/ran"\n' >"$dir/butler"
chmod +x "$dir/butler"
# An affirmative stdin must never authorize removal when the shell reads a pipe.
no_tty() {
    status=0
    setsid -w sh -c '
        if ( : </dev/tty ) 2>/dev/null; then echo "Unexpected controlling tty"; exit 2; fi
        exec "$@"
    ' detached "$@" >"$root/log" 2>&1 || status=$?
    [ "$status" -eq 1 ] || { cat "$root/log"; exit 1; }
    grep -q 'Nothing was changed' "$root/log"
    cmp "$root/before" "$HOME/.bashrc"
    [ -f "$dir/butler" ] && [ -f "$dir/.butler-install-sh" ] || exit 1
}
cp install.sh "$root/sh"
if command -v setsid >/dev/null; then
    echo yes >"$root/input"
    for name in sh -sh -bash; do
        [ "$name" = sh ] || cp install.sh "$root/$name"
        no_tty sh "$root/$name" --uninstall --force <"$root/input"
        echo "PASS: $name without tty rejected stdin yes (exit $status)"
    done
    no_tty sh -s -- --uninstall --force <"$root/sh"
    echo 'PASS: sh -s without tty stopped unchanged'
    if command -v bash >/dev/null; then
        # Do not pass a script filename: it would replace the login shell's $0.
        no_tty bash -c 'exec -a -sh bash --noprofile --norc -c "$1"' launcher '
            [ "$0" = -sh ] || exit 3
            set -- --uninstall --force
            . "$TMPDIR/sh"
        ' <"$root/input"
        echo 'PASS: real argv0 -sh rejected stdin yes'
    else
        echo 'SKIP: real argv0 -sh (bash unavailable)'
    fi
else
    echo 'SKIP: detached shell tests including real argv0 -sh (setsid unavailable)'
fi
if command -v script >/dev/null; then
    for answer in n y; do
        status=0
        printf '%s\n' "$answer" | SHELL=/bin/sh script -qec 'cat "$TMPDIR/sh" | sh -s -- --uninstall --force' /dev/null >"$root/log" 2>&1 || status=$?
        grep -Fq '[y/N]' "$root/log"
        if [ "$answer" = n ]; then
            [ "$status" -eq 1 ]
            grep -q 'Nothing was changed' "$root/log"
            cmp "$root/before" "$HOME/.bashrc"
            [ -f "$dir/butler" ] && [ -f "$dir/.butler-install-sh" ] || exit 1
        else
            [ "$status" -eq 0 ]
            [ ! -e "$dir/butler" ] && [ ! -e "$dir/.butler-install-sh" ] || exit 1
            cmp "$root/original" "$HOME/.bashrc"
            cp "$root/before" "$HOME/.bashrc"
            : >"$dir/butler"
            : >"$dir/.butler-install-sh"
        fi
        echo "PASS: piped sh with pty: $answer"
    done
else
    echo 'SKIP: pty y/n (script unavailable)'
fi
for answer in unforced no eof yes; do
    set -- --uninstall
    if [ "$answer" != unforced ]; then set -- "$@" --force; fi
    if [ "$answer" = eof ]; then : >"$root/input"; else echo "$answer" >"$root/input"; fi
    status=0
    sh install.sh "$@" <"$root/input" || status=$?
    if [ "$answer" = yes ]; then
        [ "$status" -eq 0 ] && [ ! -e "$dir/butler" ] && [ ! -e "$dir/.butler-install-sh" ] || exit 1
        cmp "$root/original" "$HOME/.bashrc"
    else
        [ "$status" -ne 0 ] && [ -f "$dir/butler" ] && [ -f "$dir/.butler-install-sh" ] || exit 1
        cmp "$root/before" "$HOME/.bashrc"
    fi
    [ ! -e "$HOME/ran" ]
    grep -qx keep "$HOME/.local/bin/butler"
    echo "PASS: $answer"
done
sh install.sh --dir "$dir" --uninstall --force </dev/null >"$root/log" 2>&1
if grep -Fq '[y/N]' "$root/log"; then exit 1; fi
echo 'PASS: empty target needs no prompt'
cp "$root/before" "$HOME/.bashrc"
status=0
sh install.sh --uninstall --force </dev/null >"$root/log" 2>&1 || status=$?
[ "$status" -eq 1 ]
grep -Fq 'PATH' "$root/log"
grep -Fq '[y/N]' "$root/log"
if grep -Fq -e "$dir/butler" -e "$dir/.butler-install-sh" -e 'marker' "$root/log"; then exit 1; fi
cmp "$root/before" "$HOME/.bashrc"
echo 'PASS: PATH-only prompt names no binary or marker'
