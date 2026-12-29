#!/bin/sh
# Runs inside xvfb-run and a D-Bus session, as a normal user. $1 = Alfred, $IM = "magick" or empty.
# Test only: the web engine's own sandbox does not work inside a container.
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 LIBGL_ALWAYS_SOFTWARE=1
# Signal from inside the new session so the stat check cannot race setsid.
# $1 must expand in the child shell.
# shellcheck disable=SC2016
setsid sh -c ': > /tmp/alfred.ready && exec "$1"' sh "$1" > /tmp/alfred.log 2>&1 &
p=$!
n=0
until [ -f /tmp/alfred.ready ]; do
  if [ "$n" -ge 5 ]; then echo "Alfred session not ready after 5 s" >&2; exit 1; fi
  sleep 1
  n=$((n + 1))
done
IFS= read -r line < "/proc/$p/stat" || { echo "Cannot verify Alfred session $p" >&2; exit 1; }
# shellcheck disable=SC2086
set -- ${line##*) }
[ "$4" = "$p" ] || { echo "Alfred PID $p is not the session leader (SID $4)" >&2; exit 1; }
# wait for the window, up to 90 seconds
n=0
until xwininfo -root -tree | grep -qi alfred; do
  n=$((n + 1))
  if [ "$n" -gt 90 ] || ! kill -0 "$p" 2>/dev/null; then echo "no window of Alfred"; cat /tmp/alfred.log; exit 1; fi
  sleep 1
done
echo "window after $n s"
xprop -name Alfred WM_CLASS > /tmp/wmclass.txt || { echo "xprop failed"; exit 1; }
# wait until the page is drawn (many colours), up to 60 seconds
n=0
while [ "$n" -lt 30 ]; do
  # shellcheck disable=SC2086 # $IM is empty or one word
  $IM import -window root /tmp/shot.png
  # shellcheck disable=SC2086
  c=$($IM identify -format '%k' /tmp/shot.png)
  if [ "$c" -gt 30 ]; then break; fi
  n=$((n + 1)); sleep 2
done
# shellcheck disable=SC2086
$IM identify -format '%wx%h, %k colours\n' /tmp/shot.png > /tmp/shot.txt
kill -0 "$p" || { echo "Alfred stopped"; cat /tmp/alfred.log; exit 1; }
kill "$p" || exit 1

# Reparented WebKit helpers keep the session ID. Docker PID 1 may leave zombies.
session_live() {
  for stat in /proc/[0-9]*/stat; do
    IFS= read -r line 2>/dev/null < "$stat" || continue
    # Strip through the last ') ' since the name can contain spaces and ')'.
    # The remaining fields start with state, parent PID, group ID, session ID.
    # shellcheck disable=SC2086
    set -- ${line##*) }
    if [ "$4" = "$p" ] && [ "$1" != Z ]; then return 0; fi
  done
  return 1
}

n=0
while session_live; do
  if [ "$n" -ge 30 ]; then echo "Alfred session $p still running 30 s after TERM" >&2; exit 1; fi
  sleep 1
  n=$((n + 1))
done
wait "$p" || { status=$?; [ "$status" -eq 127 ] || [ "$status" -eq 143 ] || exit "$status"; }
