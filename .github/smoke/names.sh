#!/bin/sh
# Is one of our names or file names taken by a package of this system? Fails when it is.
# Our names: butler, alfred-butler; our files: /usr/bin/butler, /usr/bin/butler-desktop. ("alfred" is shown only.)
. /etc/os-release
echo "=== $PRETTY_NAME"
bad=0
retry() { n=1; while ! "$@"; do if [ "$n" -ge 3 ]; then return 1; fi; n=$((n + 1)); sleep 5; done; }
taken() { echo "TAKEN: $1"; bad=1; }
if command -v apt-get >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  retry apt-get update -qq >/dev/null
  retry apt-get install -y -qq apt-file >/dev/null
  retry apt-file update >/dev/null
  for n in butler alfred-butler butler-vc; do
    if [ -n "$(apt-cache madison "$n" 2>/dev/null)" ]; then taken "name $n"; fi
  done
  echo "name alfred: [$(apt-cache madison alfred 2>/dev/null | head -1)]"
  # the search must find the file of the package alfred, else it does not work and proves nothing
  apt-file search --regexp '/usr/sbin/alfred$' | grep -q '^alfred:' || { echo "apt-file does not work"; bad=1; }
  hits=$(apt-file search --regexp '/usr/(s?bin|games)/(butler|butler-desktop|alfred-butler)$')
  if [ -n "$hits" ]; then taken "file: $hits"; fi
elif command -v dnf >/dev/null; then
  retry dnf makecache -q >/dev/null
  for n in butler alfred-butler butler-vc; do
    if [ -n "$(dnf -q list --available "$n" 2>/dev/null)" ]; then taken "name $n"; fi
  done
  echo "name alfred: [$(dnf -q list --available alfred 2>/dev/null | tail -1)]"
  [ -n "$(dnf -q provides /usr/bin/bash 2>/dev/null)" ] || { echo "dnf provides does not work"; bad=1; }
  for f in /usr/bin/butler /usr/bin/butler-desktop; do
    if [ -n "$(dnf -q provides "$f" 2>/dev/null)" ]; then taken "file $f"; fi
  done
else
  retry zypper -n ref >/dev/null
  zypper -n se -x bash 2>&1 | grep -q 'bash' || { echo "zypper search does not work"; bad=1; }
  for n in butler alfred-butler butler-vc; do
    if ! zypper -n se -x "$n" 2>&1 | grep -q 'No matching items found'; then taken "name $n"; fi
  done
  for f in /usr/bin/butler /usr/bin/butler-desktop; do
    if ! zypper -n se --provides -x "$f" 2>&1 | grep -q 'No matching items found'; then taken "file $f"; fi
  done
fi
if [ "$bad" = 0 ]; then echo "RESULT $PRETTY_NAME: names and files are free"; fi
exit "$bad"
