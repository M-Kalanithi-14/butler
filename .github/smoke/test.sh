#!/bin/sh
# Clean container: install the old package, update, go back, remove; as the guide will show. Run as root. Needs /pkgs and /smoke.
set -eu
. /etc/os-release
echo "=== $PRETTY_NAME"
if command -v apt-get >/dev/null; then K=deb; E=deb; export DEBIAN_FRONTEND=noninteractive
elif command -v dnf >/dev/null; then K=dnf; E=rpm
else K=zypper; E=rpm; fi

fail() { echo "FAIL: $*"; exit 1; }
# set -e does not stop on "! cmd", so a refusal is written out
no() { if "$@"; then fail "$*"; fi; }
# network steps: three attempts
retry() {
  n=1
  while ! "$@"; do
    if [ "$n" -ge 3 ]; then fail "three attempts: $*"; fi
    n=$((n + 1)); sleep 5
  done
}
# the install commands of the guide, with -y only
inst() {
  case $K in
    deb) apt install -y "$@" ;;
    dnf) dnf install -y "$@" ;;
    zypper) zypper -n --no-gpg-checks install -y --allow-unsigned-rpm "$@" ;;
  esac
}
# going back to an older package needs one more word on each system
down() {
  case $K in
    deb) apt install -y --allow-downgrades "$@" ;;
    dnf) dnf downgrade -y "$@" ;;
    zypper) zypper -n --no-gpg-checks install -y --allow-unsigned-rpm --oldpackage "$@" ;;
  esac
}
remove() {
  case $K in
    deb) apt remove -y "$@" ;;
    dnf) dnf remove -y "$@" ;;
    zypper) zypper -n remove -y "$@" ;;
  esac
}
pname() { if [ $K = deb ]; then dpkg-deb -f "$1" Package; else rpm -qp --qf '%{NAME}\n' "$1"; fi; }
pver() { if [ $K = deb ]; then dpkg-query -W -f='${Version}' "$1"; else rpm -q --qf '%{VERSION}-%{RELEASE}' "$1"; fi; }
pfiles() {
  if [ $K = deb ]; then dpkg -L "$1"; else rpm -ql "$1"; fi | while read -r f; do
    if [ -f "$f" ]; then echo "$f"; fi
  done
}
pinfo() {
  if [ $K = deb ]; then
    dpkg-deb -I "$1"
  else
    rpm -qpi "$1"; rpm -qp --requires "$1"
    echo "weak dependencies:"; rpm -qp --suggests --recommends "$1"
  fi
}
isin() {
  if [ $K = deb ]; then dpkg -s "$1" 2>/dev/null | grep -q 'Status: install ok installed'; else rpm -q "$1" >/dev/null 2>&1; fi
}
as() { su -s /bin/sh tester -c "HOME=/home/tester; cd \$HOME; $1"; }
homelist() { find /home/tester -type f ! -name '*-wal' ! -name '*-shm' ! -name '*-journal' | sort > "$1"; }
# no script that runs as root: none of preinst, postinst, prerm, postrm; no rpm script
check_noscripts() {
  if [ $K = deb ]; then
    d=$(mktemp -d); dpkg-deb -e "$1" "$d"
    for s in preinst postinst prerm postrm; do
      if [ -e "$d/$s" ]; then fail "$s in $1"; fi
    done
  else
    rpm -qp --scripts "$1" > /tmp/rpm-scripts
    if [ -s /tmp/rpm-scripts ]; then cat /tmp/rpm-scripts; fail "script in $1"; fi
  fi
}
# every file of the package belongs to root:root and has mode 0755 or 0644
check_owner() {
  while read -r f; do
    o=$(stat -c '%U:%G' "$f"); m=$(stat -c '%a' "$f")
    if [ "$o" != root:root ]; then fail "$f is $o"; fi
    case $m in 755|644) ;; *) fail "$f has mode $m" ;; esac
  done < "$1"
}
# nothing of the build machine in a program
check_paths() {
  for b in "$@"; do
    if grep -aqE '/home/runner|/github/(workspace|home)|/runner/work|/root/\.cargo' "$b"; then
      grep -aoE '(/home/runner|/github/(workspace|home)|/runner/work|/root/\.cargo)[A-Za-z0-9_./-]*' "$b" | sort -u | head -5
      fail "path of the build machine in $b"
    fi
  done
}

# tools that a bare container may not have (names checked in the package index of each system)
case $K in
  deb) retry apt-get update -qq ;;
  dnf) retry dnf install -y -q util-linux findutils diffutils shadow-utils >/dev/null ;;
  zypper) retry zypper -n install -y util-linux findutils diffutils shadow >/dev/null ;;
esac
useradd -m tester
NB=$(ls /pkgs/butler-new/*."$E"); OB=$(ls /pkgs/butler-old/*."$E")
NA=$(ls /pkgs/alfred-new/*."$E"); OA=$(ls /pkgs/alfred-old/*."$E")
BP=$(pname "$NB"); AP=$(pname "$NA"); echo "packages: $BP $AP"
echo "--- metadata"; pinfo "$NB"; pinfo "$NA"
check_noscripts "$NB"; check_noscripts "$NA"; check_noscripts "$OB"; check_noscripts "$OA"

echo "--- Butler: install the old one"
retry inst "$OB"; BOLD=$(pver "$BP"); echo "installed $BOLD"
as 'butler --version'
as 'butler config set --global user.name Tester && butler config set --global user.email t@example.invalid'
as 'mkdir proj && cd proj && echo hello > a.txt && butler init && butler commit -m first && butler log'
ldd /usr/bin/butler > /tmp/ldd-b 2>&1 || true
cat /tmp/ldd-b; grep -qE 'not a dynamic|statically linked' /tmp/ldd-b
check_paths /usr/bin/butler
echo "--- Butler: package manager owns updates"
case $K in
  deb) upgrade='sudo apt update && sudo apt install --only-upgrade butler' ;;
  dnf) upgrade='sudo dnf upgrade butler' ;;
  zypper) upgrade='sudo zypper refresh && sudo zypper update butler' ;;
esac
before=$(sha256sum /usr/bin/butler)
for args in '--check' ''; do
  notice=$(as "butler update $args </dev/null")
  echo "$notice"
  echo "$notice" | grep -F 'package manager'
  echo "$notice" | grep -F "$upgrade"
  echo "$notice" | grep -F 'github.com/M-Kalanithi-14/butler/releases'
  echo "$notice" | no grep -F 'Run `butler update`'
  [ "$before" = "$(sha256sum /usr/bin/butler)" ]
done
echo "--- Butler: update to the new one"
retry inst "$NB"; BNEW=$(pver "$BP"); echo "now $BNEW"
[ "$BOLD" != "$BNEW" ]
as 'butler --version; cd proj && butler log | grep first'
echo "--- Butler: back to the old one, the project stays"
retry down "$OB"; [ "$(pver "$BP")" = "$BOLD" ]
as 'cd proj && butler log | grep first'
retry inst "$NB"; [ "$(pver "$BP")" = "$BNEW" ]
echo "--- Butler: remove"
pfiles "$BP" > /tmp/bfiles; cat /tmp/bfiles; grep -qx /usr/bin/butler /tmp/bfiles
grep -q '/usr/share/doc/butler/copyright\|/usr/share/licenses/butler/' /tmp/bfiles
cmp /usr/share/licenses/butler/Butler-THIRD-PARTY.txt /pkgs/butler-new/Butler-THIRD-PARTY.txt
check_owner /tmp/bfiles
homelist /tmp/home-b1
remove "$BP"
no isin "$BP"
while read -r f; do [ ! -e "$f" ] || fail "left over: $f"; done < /tmp/bfiles
no command -v butler
homelist /tmp/home-b2; diff /tmp/home-b1 /tmp/home-b2
[ -f /home/tester/proj/a.txt ]
[ -d /home/tester/proj/.butler ]
[ -f /home/tester/.config/butler/config.toml ]

echo "--- Alfred: install the old one (the system parts must come by themselves)"
retry inst "$OA"; AOLD=$(pver "$AP"); echo "installed $AOLD"
pfiles "$AP" > /tmp/afiles; cat /tmp/afiles
ALF=$(grep '^/usr/bin/' /tmp/afiles)
grep -q '^/usr/share/applications/.*\.desktop$' /tmp/afiles
grep -q '^/usr/share/icons/' /tmp/afiles
cmp /usr/share/licenses/alfred-butler/Alfred-THIRD-PARTY.txt /pkgs/alfred-old/Alfred-THIRD-PARTY.txt
check_owner /tmp/afiles
cat /usr/share/applications/alfred-butler.desktop
ldd "$ALF" > /tmp/ldd-a 2>&1 || true
cat /tmp/ldd-a; no grep 'not found' /tmp/ldd-a
check_paths "$ALF"
no isin butler
echo "--- Alfred: update to the new one, back to the old one, and again to the new one"
retry inst "$NA"; ANEW=$(pver "$AP"); echo "now $ANEW"
[ "$AOLD" != "$ANEW" ]
retry down "$OA"; [ "$(pver "$AP")" = "$AOLD" ]
[ -f /home/tester/proj/a.txt ]
retry inst "$NA"; [ "$(pver "$AP")" = "$ANEW" ]
echo "--- Alfred: start under a virtual display"
case $K in
  deb) retry apt-get install -y -qq xvfb xauth imagemagick x11-utils dbus-x11 fonts-dejavu-core >/dev/null ;;
  dnf) retry dnf install -y -q xorg-x11-server-Xvfb xorg-x11-xauth ImageMagick xwininfo xprop dbus-daemon dejavu-sans-fonts >/dev/null ;;
  zypper)
    retry zypper -n install -y xvfb-run xauth ImageMagick xwininfo xprop dejavu-fonts >/dev/null
    zypper -n install -y dbus-1-daemon >/dev/null || retry zypper -n install -y dbus-1 >/dev/null ;;
esac
if [ ! -s /etc/machine-id ]; then tr -d - < /proc/sys/kernel/random/uuid > /etc/machine-id; fi
IM=''
if command -v magick >/dev/null; then IM=magick; fi
if command -v dbus-run-session >/dev/null; then DB='dbus-run-session --'; else DB='dbus-launch --exit-with-session'; fi
cp /smoke/run-alfred.sh /tmp/run-alfred.sh
as "IM='$IM' xvfb-run -a -s '-screen 0 1280x800x24' $DB sh /tmp/run-alfred.sh $ALF"
cat /tmp/shot.txt; cp /tmp/shot.png "/shots/$ID.png"
[ "$(sed 's/.*, \([0-9]*\) colours/\1/' /tmp/shot.txt)" -gt 30 ]
# the menu entry belongs to the window: StartupWMClass is the instance or the class of the window
cat /tmp/wmclass.txt
SC=$(sed -n 's/^StartupWMClass=//p' /usr/share/applications/alfred-butler.desktop)
[ -n "$SC" ]
grep -q "\"$SC\"" /tmp/wmclass.txt
echo "--- Alfred: remove"
homelist /tmp/home-a1
remove "$AP"
no isin "$AP"
while read -r f; do [ ! -e "$f" ] || fail "left over: $f"; done < /tmp/afiles
homelist /tmp/home-a2; diff /tmp/home-a1 /tmp/home-a2
[ -f /home/tester/proj/a.txt ]
[ -f /home/tester/.config/butler/config.toml ]
echo "RESULT $PRETTY_NAME: ALL OK"
