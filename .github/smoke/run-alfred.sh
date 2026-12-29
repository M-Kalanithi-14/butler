#!/bin/sh
# Runs inside xvfb-run and a D-Bus session, as a normal user. $1 = Alfred, $IM = "magick" or empty.
# Test only: the web engine's own sandbox does not work inside a container.
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 LIBGL_ALWAYS_SOFTWARE=1
"$1" > /tmp/alfred.log 2>&1 &
p=$!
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
kill "$p"
