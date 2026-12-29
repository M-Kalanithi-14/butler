#!/bin/sh
# Runs inside a bare container as a normal user. /work holds `butler` and `files/` (r.docx, r.pdf, r.png).
set -eu
B=/work/butler
export HOME=/tmp/home
mkdir -p "$HOME/p"
cd "$HOME/p"
id -u | grep -qv '^0$' || { echo "must not run as root"; exit 1; }

"$B" --version
"$B" init
"$B" config set user.name Tester >/dev/null
printf 'one\n' > a.txt
cp /work/files/r.docx /work/files/r.pdf /work/files/r.png .
"$B" commit -m first
printf 'two\n' > a.txt
"$B" diff | grep -q 'two'
"$B" commit -m second
"$B" log | grep -q first
printf 'three\n' > a.txt
"$B" restore --force a.txt
grep -q two a.txt
# the pdf adapter calls pdftotext (poppler-utils), a separate program; without it Butler says so and uses the binary view
for f in r.docx r.pdf r.png; do
  echo "$f: $("$B" adapters test "$f" 2>&1 | head -1)"
done
"$B" adapters test r.docx | grep -q 'selected: docx'
"$B" adapters test r.pdf 2>&1 | grep -q "selected: pdf\|adapter 'pdf' cannot read r.pdf: .*pdftotext"
"$B" adapters test r.png | grep -q 'selected: image'

# musl: time zone, locale, certificates, DNS
echo "tzdata present: $([ -d /usr/share/zoneinfo ] && echo yes || echo no)"
TZ=Asia/Kolkata LANG=C.UTF-8 "$B" log | head -4
TZ=America/New_York LANG=de_DE.UTF-8 "$B" log | head -4
set +e
res=$("$B" update --check 2>&1)
code=$?
set -e
echo "update --check (exit $code): $res"
if echo "$res" | grep -qi 'certificate\|unknown issuer\|tls\|dns\|resolve\|lookup'; then
  echo "TLS or DNS problem"; exit 1
fi
echo SMOKE-OK
