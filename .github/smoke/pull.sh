#!/bin/sh
# docker pull with three attempts: a registry hiccup must not make a run red.
n=1
while ! docker pull -q "$1" > /dev/null; do
  if [ "$n" -ge 3 ]; then echo "docker pull $1 failed three times"; exit 1; fi
  n=$((n + 1)); sleep 10
done
