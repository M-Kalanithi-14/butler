#!/bin/sh
# Installs or updates Butler for this user on Linux (x86_64), without sudo.
#   curl -fsSL https://raw.githubusercontent.com/M-Kalanithi-14/butler/main/install.sh | sh
# Only the last line starts the install, so an incomplete script does nothing.

die() { printf '%s\n' "$*" >&2; exit 1; }
say() { printf '%s\n' "$*"; }

# One download over HTTPS only (also for redirects). The test copy of this script removes the protocol flags.
dl() { curl -fsL --proto '=https' --proto-redir '=https' --tlsv1.2 --connect-timeout 30 --speed-time 30 --speed-limit 1 -o "$2" "$1" </dev/null; }

# Is $1 a SHA-256 in hex?
okhex() {
    [ "${#1}" -eq 64 ] || return 1
    case $1 in *[!0-9a-f]*) return 1 ;; esac
}

# Is $1 a version like 1.2.3?
okver() {
    case $1 in
        *[!0-9.]* | "") return 1 ;;
        [0-9]*.[0-9]*.[0-9]*) return 0 ;;
    esac
    return 1
}

# Shows the options.
usage() {
    printf '%s\n' 'Installs Butler for this user in ~/.local/bin. No administrator rights, no sudo.' '' \
        "Install:  curl -fsSL $RAW | sh" "Options:  $CMD OPTION" '' \
        '  --version X.Y.Z  install only the release whose checksum is pinned in this script' \
        '  --dir FOLDER     install in this folder (full path) instead of ~/.local/bin' \
        '  --no-path        do not change any start file; show the PATH line instead' \
        "  --force          replace a butler that this script did not install: $CMDF --force" \
        "  --uninstall      remove what this script installed and its PATH line (the line that lets the terminal find butler): $CMD --uninstall" \
        '  --alfred         also install verified Alfred in ~/.local/bin and the applications menu' \
        '  --help           show this text' \
        'A second run updates Butler. Projects, versions and settings are never touched.'
}

# A signal (Ctrl+C, hang-up, terminate): says where it stopped; the exit trap (clean) then cleans up.
stop() {
    trap '' HUP INT TERM
    if [ "$UNINST" = 1 ]; then
        T="Part of the removal may be done and no start file is left half written. Run the same command again to finish."
    elif [ "$DONE" -eq 1 ]; then
        T="Butler is installed in $DIR, but the line that lets your terminal find it (the PATH line) may be missing. Run the same command again to finish."
    elif [ "$UPD" -eq 1 ]; then
        T="Nothing was changed: the old Butler is still in $DIR. Run the same command again to update."
    else
        T="Nothing was installed and nothing was changed. Run the same command again to install."
    fi
    printf '\nStopped. %s\n' "$T"
    exit 1
}

# Always runs on exit: removes temporary files, puts a half written start file back, removes new empty folders.
clean() {
    trap '' HUP INT TERM
    if [ "$PLACING" = 1 ] && [ "$DONE" = 0 ] && [ ! -e "$TMP" ]; then
        if [ -n "$OLD" ]; then
            mv -f "$OLD" "$BT" || say "Restore the previous Butler from $OLD."
            OLD=
        else
            rm -f "$BT"
        fi
    fi
    [ "$NEWMARK" = 0 ] || [ "$DONE" = 1 ] || rm -f "$DIR/$MK"
    [ -z "$OLD" ] || rm -f "$OLD"
    [ -z "$TMP" ] || rm -f "$TMP"
    [ -z "$W" ] || rm -f "$W"
    [ "$WR" -ne 1 ] || restore
    [ -z "$B" ] || rm -f "$B"
    [ "$DONE" = 0 ] && [ -n "$FIRST" ] || return 0
    [ "$UNINST" = 0 ] || default_dirs || return 0
    while rmdir "$LAST" 2>/dev/null && [ "$LAST" != "$FIRST" ]; do
        LAST=${LAST%/*}
        while [ "${LAST%/}" != "$LAST" ]; do LAST=${LAST%/}; done
    done
}

# Does standard input have the same SHA-256 as the file $1 (an empty sum is never the same)? Pipes, no $(...): bash runs a trap inside one.
same() {
    sha256sum | {
        read -r H _
        sha256sum <"$1" | {
            read -r I _
            [ -n "$H" ] && [ "$H" = "$I" ]
        }
    }
}

# Puts the old content of the start file F back from its copy B, and removes the copy.
restore() {
    if cat "$B" >"$F" 2>/dev/null && same "$B" <"$F"; then
        rm -f "$B"
    else
        say "$F could not be put back as it was. Its old content is in $B."
    fi
    WR=0
    B=
}

# Writes the first N bytes of the file SRC into the start file F; the old content stays beside F until the write is checked.
setfile() {
    [ -w "$F" ] || return 1
    B=$(mktemp "$F.butler-old.XXXXXX") || {
        B=
        return 1
    }
    cat "$F" >"$B" 2>/dev/null
    if ! same "$B" <"$F"; then
        rm -f "$B"
        B=
        return 1
    fi
    WR=1
    if dd if="$SRC" bs=1 count="$N" >"$F" 2>/dev/null && [ "$(wc -c <"$F")" -eq "$N" ] &&
        dd if="$SRC" bs=1 count="$N" 2>/dev/null | same "$F"; then
        WR=0
        rm -f "$B"
        B=
        return 0
    fi
    restore
    return 1
}

# Takes the Butler line out of the start file F (patterns in PAT). grep ends every line: a last line without one loses its break too.
unline() {
    W=$(mktemp) || return 1
    SZ=$(wc -c <"$F")
    M=$(grep -xFf "$PAT" "$F" | wc -c)
    grep -vxFf "$PAT" "$F" >"$W" 2>/dev/null
    N=$(wc -c <"$W")
    if [ "$N" -gt 0 ] && ! ends_in_newline "$SZ"; then
        N=$((N - 1))
    fi
    NEW=0
    grep -qF "$LM:new" "$F" && NEW=1
    SRC=$W
    if [ "$N" -eq $((SZ - M)) ] && setfile; then
        if [ "$N" -eq 0 ] && [ "$NEW" = 1 ] && [ ! -L "$F" ]; then
            rm -f "$F"
        fi
        rm -f "$W"
        W=
        return 0
    fi
    rm -f "$W"
    W=
    return 1
}

# Never run an existing program to decide whether we own it.
ours() {
    [ -f "$DIR/$MK" ] && [ ! -L "$DIR/$MK" ] && [ -f "$DIR/butler" ] && [ ! -L "$DIR/butler" ]
}

# Only the default location can claim folders, never through a link.
default_dirs() {
    [ "$GIVEN" = 0 ] && [ "$DIR" = "$HOME/.local/bin" ] || return 1
    P=$DIR
    while [ -n "$P" ] && [ ! -L "$P" ]; do P=${P%/*}; done
    [ -z "$P" ]
}

# Only a new marker records the default folders we made, parent first.
record_dirs() {
    default_dirs && [ -n "$FIRST" ] || return 0
    set -- "$DIR"
    [ "$FIRST" = "$DIR" ] || set -- "$HOME/.local" "$DIR"
    printf 'created=%s\n' "$@" && return 0
    rm -f "$DIR/$MK"
    return 1
}

ends_in_newline() {
    [ "$(dd if="$F" bs=1 skip="$(($1 - 1))" 2>/dev/null | wc -l)" -eq 1 ]
}

# Calls the function $1 for every start file that exists (F is the file).
eachfile() {
    [ -n "${HOME:-}" ] || return 0
    for F in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.config/fish/config.fish" "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
        [ ! -f "$F" ] || "$1"
    done
}

path_target() { if grep -qxFf "$PAT" "$F" 2>/dev/null; then TARGETS="$TARGETS PATH line in $F"; fi; }

# Takes the Butler line out of the start file F, or says which line to take out by hand.
rmline() {
    grep -qxFf "$PAT" "$F" 2>/dev/null || return 0
    if unline; then
        say "Took the Butler line out of $F."
    else
        say "Could not change $F, so the Butler line is still in it. Take this line out of the file yourself:"
        grep -xFf "$PAT" "$F"
        RC=1
    fi
}

# Is $1 a full path without tricks (what usedir accepts)?
okdir() {
    case $1 in /*[!/]*) ;; *) return 1 ;; esac
    case $1/ in *'"'* | *'$'* | *'`'* | *"\\"* | *"$NL"* | */../* | */./*) return 1 ;; esac
}

# Reads the folders that the Butler lines of the start file F name: the first is FOUND, the first other one SECOND.
getdir() {
    while IFS= read -r X || [ -n "$X" ]; do
        case $X in
            *" $LM" | *" $LM:new") ;;
            *) continue ;;
        esac
        Y=$X
        case $X in
            'export PATH="'*)
                X=${X#'export PATH="'}
                X=${X%%":\$PATH\""*} ;;
            'set -gx PATH "'*)
                X=${X#'set -gx PATH "'}
                X=${X%%"\" \$PATH"*} ;;
            *) continue ;;
        esac
        if ! okdir "$X"; then
            say "A Butler line in $F was changed by hand, so it stays: $Y"
            continue
        fi
        if [ -z "$FOUND" ]; then
            FOUND=$X
        elif [ "$X" != "$FOUND" ] && [ -z "$SECOND" ]; then
            SECOND=$X
        fi
    done <"$F"
}

# Removes the Butler lines of the start files and the butler file that this script installed.
do_uninstall() {
    FOUND='' SECOND=''
    if [ "$GIVEN" = 0 ]; then
        eachfile getdir
        if [ -n "$FOUND" ] && [ "$FOUND" != "$DIR" ]; then
            DIR=$FOUND
            usedir
            quote "$DIR"
            CMD="$CMD0 --dir $Q"
            say "The folder of Butler was found in your start files: $DIR"
            [ "$FORCE" = 1 ] || die "Only a start file names this folder. Nothing was changed. To remove it anyway: $CMD --uninstall --force"
        fi
    fi
    [ ! -d "$DIR/butler" ] || die "$DIR/butler is a folder, not a file. Nothing was removed."
    PAT=$(mktemp) || die "Could not make a temporary file. Nothing was removed."
    TMP=$PAT RC=0
    printf '%s\n' "$LB" "$LB:new" "$LF" "$LF:new" >"$PAT" 2>/dev/null || die "Could not write a temporary file (is the disk full?). Nothing was removed."
    if [ "$FORCE" = 1 ]; then
        TARGETS=
        if [ -e "$DIR/butler" ] || [ -L "$DIR/butler" ]; then
            TARGETS=" $DIR/butler"
            if [ -e "$DIR/$MK" ] || [ -L "$DIR/$MK" ]; then TARGETS="$TARGETS $DIR/$MK"; fi
        fi
        eachfile path_target
        if [ -n "$TARGETS" ]; then
            printf 'Remove%s? [y/N] ' "$TARGETS" >&2
            case ${0##*/} in
                sh|bash|dash|ash|ksh|zsh|-*sh) IFS= read -r answer </dev/tty || answer= ;;
                *) IFS= read -r answer || answer= ;;
            esac
            case $answer in y|Y|[Yy][Ee][Ss]) ;; *) die 'Nothing was changed.' ;; esac
        else
            say "Nothing to remove in $DIR."
            return 0
        fi
    fi
    eachfile rmline
    if ours || { [ "$FORCE" = 1 ] && { [ -e "$DIR/butler" ] || [ -L "$DIR/butler" ]; }; }; then
        CREATED=
        # Match the entire marker against known paths. Never take a path from it.
        if ours && default_dirs && [ -s "$DIR/$MK" ] && [ -r "$DIR/$MK" ] && command -v sha256sum >/dev/null 2>&1; then
            if printf 'created=%s\n' "$DIR" | same "$DIR/$MK"; then
                CREATED=$DIR
            elif printf 'created=%s\n' "$HOME/.local" "$DIR" | same "$DIR/$MK"; then
                CREATED=$HOME/.local
            fi
        fi
        if rm -f "$DIR/butler" "$DIR/$MK"; then
            FIRST=$CREATED LAST=$DIR
            say "Removed $DIR/butler."
        else
            say "Could not remove $DIR/butler."
            RC=1
        fi
    elif [ -e "$DIR/butler" ] || [ -L "$DIR/butler" ]; then
        say "$DIR/butler is there, and this script cannot identify it as its own. It is left as it is. To remove it anyway: $CMD --uninstall --force"
    else
        say "No Butler from this script is in $DIR. To look in another folder: $CMD0 --uninstall --dir FOLDER"
    fi
    if [ -n "$SECOND" ]; then
        quote "$SECOND"
        say "Your start files name a second folder with Butler: $SECOND. It was not touched. To remove that one too: $CMD0 --dir $Q --uninstall"
    fi
    say "Your projects, versions and settings were not touched."
    return "$RC"
}

# Appends the line L to the start file F and checks that all of it arrived; a new file gets the tag :new.
addline() {
    SZ=0
    LINE=$L:new$NL
    if [ -e "$F" ]; then
        SZ=$(wc -c <"$F") || return 1
        LINE=$L$NL
        if [ "$SZ" -gt 0 ] && ! ends_in_newline "$SZ"; then LINE=$NL$L; fi
    fi
    printf '%s' "$LINE" >>"$F" || :
    APPENDED=$(dd if="$F" bs=1 skip="$SZ" 2>/dev/null && printf .) || return 1
    [ "$APPENDED" != "$LINE." ] || return 0
    # Roll back only a prefix of our line, never unrelated text appended by another writer.
    APPENDED=${APPENDED%.}
    case $LINE in
        "$APPENDED"?*)
            if [ -n "$APPENDED" ] && ! truncate -s "$SZ" "$F"; then
                say "Partial line appended to $F after byte $SZ: [$APPENDED]"
            fi ;;
    esac
    return 1
}

# Adds the marked line L to the start file F (the file a terminal reads when it opens), once. Failing is not an error.
addfile() {
    if grep -qxF -e "$L" -e "$L:new" "$F" 2>/dev/null; then
        say "The line that lets your terminal find butler is already in $F."
    elif addline 2>/dev/null; then
        say "Added one line to $F, so that your terminal finds butler."
    else
        say "Could not change $F or verify the write. If not all of the line arrived, repair it. Check first: the line may already be in the file:"
        say "  $L"
    fi
}

# Does the login file F run the .bashrc of the home folder? Only "." or "source" before ~/.bashrc counts, without comments. In doubt: no.
loads() { sed 's/#.*//' "$F" 2>/dev/null | grep -Eq '(^|[[:space:];&|(])(\.|source)[[:space:]]+"?(~|[$]HOME|[$][{]HOME[}])/\.bashrc"?([[:space:];&|)]|$)'; }

# Puts the PATH line into the start file of the shell; a bash login shell does not read .bashrc, so it gets its own.
setpath() {
    case ":${PATH:-}:" in *":$DIR:"*) return 0 ;; esac
    L=$LB F=''
    if [ "$NOPATH" = 0 ]; then
        case ${SHELL:-} in
            */bash) F=$HOME/.bashrc ;;
            */zsh) F=$HOME/.zshrc ;;
            */sh | */ash | */dash | sh | ash | dash) F=$HOME/.profile ;;
            */fish)
                F=$HOME/.config/fish/config.fish L=$LF
                [ -d "${F%/*}" ] || F= ;;
        esac
    fi
    if [ -z "$F" ]; then
        [ "$NOPATH" = 1 ] || say "Could not tell which start file your shell uses."
        say "$DIR is not in your PATH (the folders where the terminal looks for programs). Add this line to the start file of your shell (~/.profile for sh, ash or dash, ~/.bashrc for bash, ~/.zshrc for zsh, ~/.config/fish/config.fish for fish):"
        say "  $L"
        return 0
    fi
    addfile
    [ "$F" = "$HOME/.bashrc" ] || return 0
    for F in "$HOME/.bash_profile" "$HOME/.bash_login" "$HOME/.profile"; do
        [ ! -e "$F" ] || break
    done
    loads || addfile
}

# Installs or updates butler: checks, download, checksum, move into place, PATH line.
do_install() {
    case $(uname -s) in
        Linux) ;;
        MINGW* | MSYS* | CYGWIN*) die "This is Windows. Open PowerShell and run: irm https://m-kalanithi-14.github.io/butler/install.ps1 | iex" ;;
        *) die "Butler for Linux does not run on $(uname -s). Nothing was changed." ;;
    esac
    case $(uname -m) in
        x86_64 | amd64) ;;
        *) die "Butler for Linux is built for x86_64 only. This computer is $(uname -m). Nothing was changed." ;;
    esac
    for T in curl sha256sum mktemp; do
        command -v "$T" >/dev/null 2>&1 || die "$T is not installed. Install it with your package manager (apt, dnf, apk or pacman: the package named $T, or coreutils), then run the command again."
    done
    { okver "$BV" && okhex "$BSHA"; } || die "This copy of the install script is not the one from the website: no release is filled in. Install with: curl -fsSL $RAW | sh${NL}Nothing was changed."
    [ -n "$V" ] || V=$BV
    okver "$V" || die "--version needs three numbers, for example --version 1.2.0."
    [ "$V" = "$BV" ] || die "No pinned checksum for $V. Use the install script for that release. Nothing was changed."
    NAME=butler-$V-linux-x64
    URL=$BASE/v$V
    BT=$DIR/butler
    [ ! -d "$BT" ] || die "$BT is a folder, not a file. Nothing was changed."
    if [ "$FORCE" = 0 ]; then
        if [ -e "$BT" ] || [ -L "$BT" ]; then
            ours || die "$BT is there already, and this script cannot identify it as its own. It is left as it is. To replace it: $CMDF --force"
        else
            O=$(command -v butler 2>/dev/null) || O=
            [ -z "$O" ] || die "Another butler is installed at $O. It is left as it is, and no second copy is installed. To install one anyway: $CMDF --force"
        fi
    fi
    { [ -e "$BT" ] || [ -L "$BT" ]; } && UPD=1
    [ "$(id -u)" -ne 0 ] || say "Running as root: Butler is installed for root only, in $DIR. For another user, run this as that user. sudo is not used."
    P=$DIR
    while [ -n "$P" ] && [ ! -d "$P" ]; do
        case $P in */) ;; *) set -- "$P" "$@" ;; esac
        P=${P%/*}
    done
    # Create parents first. Only a successful mkdir proves we made a folder.
    for P; do
        mkdir "$P" 2>/dev/null || die "Could not create $DIR. Choose another folder with --dir. Nothing was changed."
        LAST=$P
        [ -n "$FIRST" ] || FIRST=$P
    done
    TMP=$(mktemp "$DIR/.butler-install.XXXXXX" 2>/dev/null) || die "No write access to $DIR. Choose another folder with --dir. Nothing was changed."
    say "Downloading Butler $V ..."
    dl "$URL/$NAME" "$TMP" || die "The download did not finish. Check the network and the free space in $DIR, then run this again. Nothing was changed."
    G=$(sha256sum "$TMP")
    [ "${G%% *}" = "$BSHA" ] || die "The downloaded file does not match its SHA-256: it is damaged or was changed on the way. Nothing was installed. Try again; if it happens again, report it at:${NL}  $ISSUES"
    chmod 755 "$TMP" || die "Could not make Butler executable. Nothing was changed."
    [ ! -L "$DIR/$MK" ] || die "The install marker is a link. Nothing was changed."
    if [ "$UPD" = 1 ]; then
        ln "$BT" "$TMP.old" || die "Could not save the old Butler. Nothing was changed."
        OLD=$TMP.old
    fi
    if [ ! -f "$DIR/$MK" ]; then
        (umask 077; set -C; [ ! -e "$DIR/$MK" ] && record_dirs >"$DIR/$MK") || die "Could not write in $DIR. Nothing was changed."
        NEWMARK=1
    fi
    PLACING=1
    mv -f "$TMP" "$BT" || die "Could not place butler in $DIR. Nothing was changed."
    "$BT" --version </dev/null >/dev/null 2>&1 || die "The downloaded file does not run on this computer. Butler for Linux needs 64-bit Linux (x86_64); other ways to get Butler:${NL}  $SITE"
    DONE=1
    say "Butler $V is installed in $DIR."
    setpath
    case ":${PATH:-}:" in
        *":$DIR:"*) say "Next: type  butler --help" ;;
        *) say "Next: open a new terminal window and type  butler --help" ;;
    esac
    [ "$ALFRED" = 0 ] || "$BT" install alfred --yes --from-install-sh </dev/null || die "Butler remains installed. Alfred failed. Retry with: butler install alfred"
    say "To remove it again: $CMD --uninstall"
}
# Quotes $1 for a shell command line (into Q), also a path with a space or an apostrophe.
quote() {
    Q='' R=$1
    while [ "$R" != "${R#*"'"}" ]; do
        P=${R%%"'"*}
        Q="$Q$P'\\''"
        R=${R#*"'"}
    done
    Q="'$Q$R'"
}

# Checks DIR (a full path without tricks) and makes the PATH lines of bash/zsh (LB) and fish (LF) for it.
usedir() {
    case $DIR in /*) ;; *) die "--dir needs a full path that starts with /." ;; esac
    while [ "${DIR%/}" != "$DIR" ]; do
        DIR=${DIR%/}
    done
    [ -n "$DIR" ] || die "--dir / is not allowed. Choose a folder."
    okdir "$DIR" || die "The folder name must not hold a quote, \$, backtick, backslash, line break, . or .. part."
    LB="export PATH=\"$DIR:\$PATH\" $LM"
    LF="set -gx PATH \"$DIR\" \$PATH $LM"
}

# Reads the options, then installs or uninstalls.
main() {
    A=
    for A; do :; done
    [ "$A" = --script-complete ] || die "This install script is incomplete, so nothing was done. Download it again."
    set -u
    BV='1.3.0'
    BSHA='95c6dd3192a55e7932589bcf311b9bd448ef17c04036b9ecbb1208dc90c561cd'
    BASE='https://github.com/M-Kalanithi-14/butler/releases/download'
    MK=.butler-install-sh
    LM='# butler-install'
    SITE=https://github.com/M-Kalanithi-14/butler
    ISSUES=$SITE/issues
    RAW=https://raw.githubusercontent.com/M-Kalanithi-14/butler/main/install.sh
    CMD0="curl -fsSL $RAW | sh -s --"
    CMD=$CMD0 CMDF=$CMD0
    NL=$(printf '\nx')
    NL=${NL%x}
    V='' DIR='' GIVEN=0 UPD=0
    NOPATH=0 FORCE=0 UNINST=0 ALFRED=0
    TMP='' OLD='' PLACING=0 NEWMARK=0 DONE=0
    FIRST='' W='' B='' WR=0
    while [ $# -gt 0 ]; do
        case $1 in
            --version)
                [ $# -ge 2 ] || die "--version needs a number, for example --version 1.2.0."
                V=$2
                shift ;;
            --dir)
                [ $# -ge 2 ] || die "--dir needs a folder (full path)."
                DIR=$2
                shift ;;
            --no-path) NOPATH=1 ;;
            --force) FORCE=1 ;;
            --uninstall) UNINST=1 ;;
            --alfred) ALFRED=1 ;;
            --help | -h) usage; exit 0 ;;
            --script-complete) ;;
            *) die "Unknown option $1. Run with --help to see the options." ;;
        esac
        shift
    done
    [ "$ALFRED$UNINST" != 11 ] || die "--alfred cannot be used with --uninstall."
    if [ -z "${HOME:-}" ] && { [ -z "$DIR" ] || [ "$NOPATH" = 0 ]; }; then
        die "HOME is not set, so this script does not know your home folder. Set HOME, or use --dir FULL_PATH together with --no-path."
    fi
    [ -z "$DIR" ] || GIVEN=1
    [ -n "$DIR" ] || DIR=$HOME/.local/bin
    usedir
    if [ "$GIVEN" = 1 ]; then
        quote "$DIR"
        CMD="$CMD0 --dir $Q"
        CMDF=$CMD
    fi
    if [ -n "$V" ]; then
        quote "$V"
        CMDF="$CMDF --version $Q"
    fi
    trap clean EXIT
    trap stop HUP INT TERM
    if [ "$UNINST" = 1 ]; then do_uninstall; else do_install; fi
}

main "$@" --script-complete
