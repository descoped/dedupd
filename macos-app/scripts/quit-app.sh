#!/bin/sh
# Quit every dedupd app that runs on this account, so that a build can be
# started in its place: only one runs at a time, and a second one only brings
# the first to the front. The app keeps nothing that needs saving, and the
# daemon goes on.
set -eu

me=$(id -u)
pgrep -U "$me" -x Dedupd >/dev/null || exit 0
echo "== Quit the running app"
pkill -U "$me" -x Dedupd || true
n=0
while pgrep -U "$me" -x Dedupd >/dev/null; do
  n=$((n + 1))
  [ "$n" -gt 50 ] && { echo "error: the app did not quit" >&2; exit 1; }
  sleep 0.2
done
