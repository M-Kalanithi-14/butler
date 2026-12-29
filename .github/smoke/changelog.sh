#!/bin/sh
# Writes the Debian changelog file of a package from the version and the date of the commit. Not kept in git.
# Usage: changelog.sh PACKAGE VERSION OUTFILE
set -eu
pkg=$1; ver=$2; out=$3
date=$(date -u -R -d "@$(git log -1 --format=%ct)")
mkdir -p "$(dirname "$out")"
cat > "$out" <<EOT
$pkg ($ver) stable; urgency=medium

  * Package of $pkg. The release notes are at
    https://github.com/M-Kalanithi-14/butler/releases

 -- M-Kalanithi-14 <74541319+M-Kalanithi-14@users.noreply.github.com>  $date
EOT
