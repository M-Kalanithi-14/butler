#!/bin/sh
# Smoke tests of the Alfred AppImage under a virtual display (SPEC-007 FR-10).
# Run as a normal user (not root) on any Linux machine that has: Xvfb, xdotool, import (ImageMagick) or scrot,
# pgrep and pkill, and for `update` also python3. Needs the test build of Alfred (debug assertions in the program
# crate): it reads BUTLER_ALFRED_TEST_SCRIPT, BUTLER_ALFRED_UPDATE_URL and BUTLER_ALFRED_UPDATE_PUBKEY.
#
#   alfred-appimage.sh distro APPIMAGE OUT   project opens, a version is saved (read back from the history), pictures
#   alfred-appimage.sh start APPIMAGE OUT    any build, also the release file: the window must open, twice, with times
#   alfred-appimage.sh release APPIMAGE PROJECT OUT
#       the RELEASE file (no test hook): started with `--open PROJECT` (a project that the test build made); the
#       page must show a file that only exists on disk, read from the picture (not blank: more than 30 colours, and
#       the text of the file name found by OCR)
#   alfred-appimage.sh update OLD_APPIMAGE NEWDIR BADDIR PUBFILE OUT OLDVER NEWVER
#       NEWDIR and BADDIR each hold one NEWVER AppImage and its .sig (BADDIR: signed with another key).
#       PUBFILE is the public test key that the test build must use.
# Exit code 0 only when every check passed; every failure says what failed.
set -u
export DISPLAY=:99

now() { date +%s.%N; }
elapsed() { awk -v a="$1" -v b="$2" 'BEGIN{printf "%.1f", b-a}'; }
die() { echo "FAIL: $*" >&2; pkill -f butler-desktop 2>/dev/null; exit 1; }
alive() { pgrep -f butler-desktop >/dev/null 2>&1; }

need() {
  for t in "$@"; do command -v "$t" >/dev/null 2>&1 || die "the tool $t is not installed"; done
}

start_x() {
  Xvfb :99 -screen 0 1280x900x24 -nolisten tcp >/dev/null 2>&1 &
  i=0
  while [ ! -S /tmp/.X11-unix/X99 ] && [ "$i" -lt 50 ]; do sleep 0.2; i=$((i + 1)); done
  [ -S /tmp/.X11-unix/X99 ] || die "Xvfb did not start"
}

shot() {
  if command -v import >/dev/null 2>&1; then import -window root "$1"; else scrot -o "$1"; fi || die "no picture could be taken"
}

# 0 when a visible window named Alfred exists while the program runs; 1 when it ended or none came in $1 seconds
win_wait() {
  n=0
  while [ "$n" -lt $(($1 * 5)) ]; do
    if xdotool search --onlyvisible --name '^Alfred' >/dev/null 2>&1 && alive; then return 0; fi
    if [ "$n" -gt 60 ] && ! alive; then return 1; fi
    sleep 0.2; n=$((n + 1))
  done
  return 1
}

setup_home() {
  mkdir -p "$1"
  export HOME="$1" BUTLER_USER_CONFIG="$1/user.toml"
  printf '[gui]\ntour = "done"\nlanguage = "en"\n' > "$BUTLER_USER_CONFIG"
}

# Waits until the page has written `key = "...value..."` in the section [test] of the user config; 1 on time-out or
# when the program ended (a short grace for a restart).
wait_key() { # key value seconds
  n=0
  while [ "$n" -lt $(($3 * 5)) ]; do
    grep "^$1 = " "$BUTLER_USER_CONFIG" 2>/dev/null | grep -q "$2" && return 0
    if [ "$n" -gt 25 ] && ! alive; then return 1; fi
    sleep 0.2; n=$((n + 1))
  done
  return 1
}

# The one AppImage in a folder, or a clear stop.
one_appimage() {
  set -- "$1"/*.AppImage
  [ "$#" -eq 1 ] && [ -e "$1" ] || die "expected exactly one .AppImage in the folder, found: $*"
  echo "$1"
}

# JS that every page script starts with: the helpers and the wait until the page is ready.
prelude() {
  cat <<'JS'
const inv = (c, a) => window.__TAURI__.core.invoke(c, a);
const call = (cmd, args) => inv("call", { cmd, args });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, ms = 90000) => { const t = Date.now(); while (!(await f())) { if (Date.now() - t > ms) throw new Error("time-out"); await wait(200); } };
const say = (k, v) => call("config_set", { global: true, key: "test." + k, value: v });
await until(() => typeof state !== "undefined" && state.T && state.T["commit.saved"]);
JS
}

mode=${1:-}

if [ "$mode" = distro ]; then
  [ $# -eq 3 ] || die "usage: distro APPIMAGE OUT"
  need Xvfb xdotool pgrep pkill
  ap=$2; out=$3
  mkdir -p "$out"; out=$(cd "$out" && pwd); cd "$out" || exit 1
  echo "== direct start, as a user would double-click it (needs FUSE) =="
  timeout 25 "$ap" > direct.txt 2>&1; echo "exit code $?" >> direct.txt; head -n 12 direct.txt
  pkill -f butler-desktop; sleep 1
  # without FUSE (a container) the direct start must say so; a machine with fusermount is not tested for this
  if command -v fusermount3 >/dev/null 2>&1 || command -v fusermount >/dev/null 2>&1; then
    echo "fusermount is installed: the FUSE message is not checked here"
  else
    grep -qi "FUSE" direct.txt || die "the direct start without FUSE did not give a message that names FUSE"
  fi
  export APPIMAGE_EXTRACT_AND_RUN=1
  setup_home "$out/home"; P="$out/home/project"; mkdir -p "$P"
  printf 'Notes from CI\n' > "$P/notes.txt"; printf 'a,b\n1,2\n' > "$P/data.csv"
  {
    echo '(async () => {'
    prelude
    cat <<JS
try {
  await call("init", { repo: "$P" });
  await handleOpen({ repo: "$P" });
  await until(() => document.body.innerText.includes("notes.txt"));
  await say("stage", "opened");
  // the shell takes the first picture and then adds the file shot1-done to the project: this is the sign to go on
  await until(async () => JSON.stringify(await call("status", { repo: "$P" })).includes("shot1-done"));
  document.getElementById("save").click();
  await until(() => document.getElementById("dlg").open);
  document.getElementById("msg").value = "First version from CI";
  const f = document.getElementById("commit-form");
  f.requestSubmit(f.querySelector("button[value=ok]"));
  await until(async () => (await call("timeline", { repo: "$P", limit: 5 })).some((c) => c.message.trim() === "First version from CI"));
  await say("history", "First version from CI");
  document.querySelector('#nav [data-view="versions"]').click();
  await until(() => document.body.innerText.includes("First version from CI"));
  await say("stage", "saved");
} catch (e) { fail(String(e)); await say("error", String(e)); }
})();
JS
  } > "$out/test.js"
  start_x
  t0=$(now)
  BUTLER_ALFRED_TEST_SCRIPT="$out/test.js" "$ap" > app.log 2>&1 &
  win_wait 120 || { shot "$out/0-no-window.png"; tail -n 15 app.log; die "no window opened"; }
  win="$(elapsed "$t0" "$(now)") s (includes unpacking)"
  wait_key stage opened 90 || { shot "$out/1-not-open.png"; tail -n 15 app.log; die "the project did not open; $(grep '^error' "$BUTLER_USER_CONFIG")"; }
  shot "$out/1-project-open.png"
  : > "$P/shot1-done"
  wait_key stage saved 90 || { shot "$out/2-not-saved.png"; tail -n 15 app.log; die "the version was not saved; $(grep '^error' "$BUTLER_USER_CONFIG")"; }
  grep -q '^history = "First version from CI"' "$BUTLER_USER_CONFIG" || die "the message is not in the history"
  shot "$out/2-version-saved.png"
  pkill -f butler-desktop
  echo "window: $win | project opened: YES | version saved and read from the history: YES" | tee result.txt
  exit 0
fi

if [ "$mode" = start ]; then
  [ $# -eq 3 ] || die "usage: start APPIMAGE OUT"
  need Xvfb xdotool pgrep pkill
  ap=$2; out=$3
  mkdir -p "$out"; out=$(cd "$out" && pwd)
  setup_home "$out/home"; start_x
  for r in 1 2; do
    t0=$(now)
    "$ap" > "$out/start$r.log" 2>&1 &
    win_wait 90 || { shot "$out/start$r-none.png"; tail -n 15 "$out/start$r.log"; die "start $r: no window"; }
    echo "start $r: window after $(elapsed "$t0" "$(now)") s"
    sleep 2; shot "$out/start$r.png"
    pkill -f butler-desktop; sleep 2
  done
  exit 0
fi

if [ "$mode" = release ]; then
  [ $# -eq 4 ] || die "usage: release APPIMAGE PROJECT OUT"
  need Xvfb xdotool pgrep pkill identify tesseract
  ap=$2; P=$3; out=$4
  [ -d "$P/.butler" ] || die "$P is not a project of Butler"
  mkdir -p "$out"; out=$(cd "$out" && pwd)
  setup_home "$out/home"; start_x
  # a file that is not saved: the page lists it by itself when it opens the project, no test hook is needed
  printf 'not saved yet\n' > "$P/quokka-unsaved.txt"
  t0=$(now)
  "$ap" --open "$P" > "$out/release.log" 2>&1 &
  win_wait 90 || { shot "$out/release-none.png"; tail -n 15 "$out/release.log"; die "the release file: no window"; }
  echo "release file: window after $(elapsed "$t0" "$(now)") s"
  n=0; ok=no
  while [ "$n" -lt 30 ]; do
    sleep 2; shot "$out/release-open.png"
    colours=$(identify -format %k "$out/release-open.png") || die "identify failed on the picture"
    tesseract "$out/release-open.png" "$out/ocr" --psm 11 > /dev/null 2>&1 || true
    if [ "$colours" -gt 30 ] && grep -qi quokka "$out/ocr.txt" 2>/dev/null; then ok=yes; break; fi
    n=$((n + 1))
  done
  pkill -f butler-desktop
  if [ "$ok" != yes ]; then
    echo "colours in the picture: ${colours:-?}; text read from the picture:"; head -n 30 "$out/ocr.txt" 2>/dev/null; tail -n 15 "$out/release.log"
    die "the page of the release file is blank or does not show the project (needs more than 30 colours and the file name)"
  fi
  echo "release file: page not blank ($colours colours), file name quokka-unsaved.txt read from the picture: YES" | tee "$out/release-result.txt"
  exit 0
fi

if [ "$mode" = update ]; then
  [ $# -eq 8 ] || die "usage: update OLD_APPIMAGE NEWDIR BADDIR PUBFILE OUT OLDVER NEWVER"
  need Xvfb xdotool pgrep pkill python3
  old=$2; good=$3; bad=$4; pub=$5; out=$6; oldver=$7; newver=$8
  mkdir -p "$out"; out=$(cd "$out" && pwd)
  start_x; failed=0

  free_port() { python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'; }

  run_case() { # name srcdir expect(good|bad)
    name=$1; src=$2; expect=$3
    W="$out/$name"; mkdir -p "$W/srv" "$W/app"
    f=$(one_appimage "$src") || exit 1; base=$(basename "$f")
    [ -f "$f.sig" ] || die "no .sig file next to $f"
    cp "$f" "$f.sig" "$W/srv/"
    sig=$(cat "$f.sig")
    port=$(free_port)
    # the manifest has the Windows entry of the published ones and the new Linux entry
    cat > "$W/srv/manifest.json" <<JSON
{"version":"$newver","notes":"test","pub_date":"2026-01-01T00:00:00Z","platforms":{
  "windows-x86_64":{"signature":"AAAA","url":"http://127.0.0.1:$port/none.exe"},
  "linux-x86_64":{"signature":"$sig","url":"http://127.0.0.1:$port/$base"}}}
JSON
    python3 -m http.server "$port" --bind 127.0.0.1 --directory "$W/srv" > "$W/http.log" 2>&1 &
    http=$!
    i=0
    until python3 -c 'import sys, urllib.request; urllib.request.urlopen(sys.argv[1], timeout=2)' "http://127.0.0.1:$port/manifest.json" 2>/dev/null; do
      i=$((i + 1)); [ "$i" -lt 50 ] || die "the test server did not answer on port $port"; sleep 0.2
    done
    cp "$old" "$W/app/Alfred.AppImage"; chmod +x "$W/app/Alfred.AppImage"
    before=$(sha256sum "$W/app/Alfred.AppImage" | cut -d' ' -f1); want=$(sha256sum "$f" | cut -d' ' -f1)
    setup_home "$W/home"
    {
      echo '(async () => {'
      prelude
      cat <<JS
const v = await inv("alfred_version"); await say("seen", "running " + v);
if (v !== "$oldver") return;
try {
  const u = await inv("update_check");
  if (!u) { await say("seen", "no update found"); return; }
  await say("seen", "found " + u.version);
  await inv("update_install", { progress: new window.__TAURI__.core.Channel(), version: u.version, lang: "en" });
  await say("seen", "install returned");
} catch (e) { await say("seen", "refused: " + e); fail(String(e)); }
})();
JS
    } > "$W/test.js"
    env -u CI BUTLER_ALFRED_UPDATE_URL="http://127.0.0.1:$port/manifest.json" BUTLER_ALFRED_UPDATE_PUBKEY="$(cat "$pub")" \
      BUTLER_ALFRED_TEST_SCRIPT="$W/test.js" "$W/app/Alfred.AppImage" > "$W/app.log" 2>&1 &
    if [ "$expect" = good ]; then want_seen="running $newver"; else want_seen="refused"; fi
    # 150 s; after the replacement the program starts again, so a short gap without a process is allowed
    n=0; dead=0; ok=no
    while [ "$n" -lt 300 ]; do
      if grep '^seen = ' "$BUTLER_USER_CONFIG" 2>/dev/null | grep -q "$want_seen"; then ok=yes; break; fi
      if alive; then dead=0; else dead=$((dead + 1)); fi
      [ "$dead" -gt 24 ] && break
      sleep 0.5; n=$((n + 1))
    done
    sleep 2; shot "$W/after.png"
    after=$(sha256sum "$W/app/Alfred.AppImage" | cut -d' ' -f1)
    pkill -f butler-desktop; kill "$http" 2>/dev/null; sleep 1
    seen=$(grep '^seen = ' "$BUTLER_USER_CONFIG" 2>/dev/null)
    echo "[$name] $seen"; tail -n 5 "$W/app.log"
    if [ "$expect" = good ]; then
      if [ "$ok" = yes ] && [ "$after" = "$want" ]; then echo "[$name] PASS: replaced itself and started again as $newver"; else echo "[$name] FAIL: ok=$ok, file replaced: $([ "$after" = "$want" ] && echo yes || echo no)"; failed=1; fi
    else
      if [ "$ok" = yes ] && [ "$after" = "$before" ] && echo "$seen" | grep -qF "refused: The signature was created with a different key than the one provided"; then echo "[$name] PASS: wrong signature refused (the updater says: signature made with a different key), file unchanged"; else echo "[$name] FAIL: ok=$ok, file unchanged: $([ "$after" = "$before" ] && echo yes || echo no)"; failed=1; fi
    fi
  }

  run_case good "$good" good
  run_case bad "$bad" bad
  exit "$failed"
fi

echo "usage: $0 distro|start|release|update ..." >&2
exit 2
