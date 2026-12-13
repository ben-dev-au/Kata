#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Quit the built Mac app with answers and an edit still queued, and check
# every one was written (decision 78: nothing answered or typed is lost when
# the app quits). Runs 3 times unless given a count.
#
# Each run starts the debug app on a made-up library in a new temporary
# folder (`--queue-test`), which holds its writer so only the drain on
# quitting writes, queues three answers and an edit, prints
# `queued`, then goes on changing the edit every 100 ms as typing would,
# printing each change; the run quits the app 100 ms later, while the last
# change still waits its half second, then reads the library: the answers
# and the last change must be there.
#
# Build the debug app first, from crates/kata-app (where tauri.conf.json is):
#   ../../app/node_modules/.bin/tauri build --debug --bundles app
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

if [[ "$(uname)" != Darwin ]]; then
  echo "quit-test.sh runs on a Mac" >&2
  exit 1
fi

runs="${1:-3}"
if [[ ! "$runs" =~ ^[1-9][0-9]{0,2}$ ]]; then
  echo "usage: quit-test.sh [runs], runs from 1 to 999" >&2
  exit 1
fi
app="target/debug/bundle/macos/Kata.app"
binary="$app/Contents/MacOS/kata-app"
if [[ ! -x "$binary" ]]; then
  echo "No app at $app: build it first (see the top of this script)" >&2
  exit 1
fi
id="$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")"
# Quitting goes to every copy of the app by its id: refuse while another runs.
if pgrep -f "Kata.app/Contents/MacOS/kata-app" >/dev/null; then
  echo "Another Kata is running: quit it first" >&2
  exit 1
fi

for ((run = 1; run <= runs; run++)); do
  folder="$(mktemp -d)"
  out="$folder/app.log"
  "$binary" --queue-test "$folder" >"$out" 2>&1 &
  pid=$!
  # Wait up to 60 s for the writes to be queued.
  for ((tries = 0; tries < 600; tries++)); do
    grep -qx queued "$out" && break
    sleep 0.1
  done
  if ! grep -qx queued "$out"; then
    kill "$pid" 2>/dev/null || true
    echo "run $run: nothing queued in 60 s (see $out)" >&2
    exit 1
  fi
  sleep 0.1
  osascript -e "tell application id \"$id\" to quit" >/dev/null
  # Wait up to 30 s for it to go.
  for ((tries = 0; tries < 300; tries++)); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  if kill -0 "$pid" 2>/dev/null; then
    kill "$pid" 2>/dev/null || true
    echo "run $run: the app didn't quit in 30 s" >&2
    exit 1
  fi
  library="$folder/library.kata"
  answers="$(sqlite3 "$library" "SELECT count(*) FROM reviews")"
  front="$(sqlite3 "$library" "SELECT front FROM cards")"
  last="$(grep '^typed ' "$out" | tail -n 1)"
  last="${last#typed }"
  # The app may quit between queueing a change and printing it: the change
  # after the last printed one counts too.
  next="After $((${last#After } + 1))"
  if [[ "$answers" != 3 || ("$front" != "$last" && "$front" != "$next") ]]; then
    echo "run $run: lost writes: $answers of 3 answers, the card reads \"$front\" (last typed \"$last\"); kept in $folder" >&2
    exit 1
  fi
  rm -rf "$folder"
  echo "run $run: 3 answers and the last change ($front) written"
done
