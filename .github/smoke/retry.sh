#!/bin/sh
# Runs a command up to three times: a package server that does not answer must not make a run red.
n=1
while ! "$@"; do
  if [ "$n" -ge 3 ]; then echo "failed three times: $*"; exit 1; fi
  n=$((n + 1)); sleep 10
done
