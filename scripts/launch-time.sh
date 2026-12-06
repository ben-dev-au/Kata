#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Launch the built Mac app a few times (5 unless given) and print each
# launch's marks from its launch log: the library opened, the first command
# answered and the first screen painted, in ms from the app's start. Also
# prints `exec_to_paint_ms`, from starting the process to the first paint,
# which includes what runs before the app's own code.
#
# Build the app first, from crates/kata-app (where tauri.conf.json is):
#   ../../app/node_modules/.bin/tauri build --bundles app -- --profile app
# Each launch opens the app's window for a moment, then quits it.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

if [[ "$(uname)" != Darwin ]]; then
  echo "launch-time.sh runs on a Mac" >&2
  exit 1
fi

runs="${1:-5}"
if [[ ! "$runs" =~ ^[1-9][0-9]{0,2}$ ]]; then
  echo "usage: launch-time.sh [runs], runs from 1 to 999" >&2
  exit 1
fi
app="target/app/bundle/macos/Kata.app"
binary="$app/Contents/MacOS/kata-app"
if [[ ! -x "$binary" ]]; then
  echo "No app at $app: build it first (see the top of this script)" >&2
  exit 1
fi
id="$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")"
log="$HOME/Library/Logs/$id/launch.log"

now_ms() { python3 -c 'import time; print(int(time.time() * 1000))'; }
lines() { if [[ -f "$log" ]]; then wc -l <"$log" | tr -d ' '; else echo 0; fi; }

for ((run = 1; run <= runs; run++)); do
  before="$(lines)"
  started="$(now_ms)"
  "$binary" >/dev/null 2>&1 &
  pid=$!
  # Wait up to 30 s for this launch's line.
  for ((tries = 0; tries < 300; tries++)); do
    [[ "$(lines)" -gt "$before" ]] && break
    sleep 0.1
  done
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  if [[ "$(lines)" -le "$before" ]]; then
    echo "run $run: no launch line in 30 s (see $log)" >&2
    exit 1
  fi
  line="$(tail -n 1 "$log")"
  at="${line%% *}"
  at="${at#at=}"
  if [[ ! "$at" =~ ^[0-9]+$ ]]; then
    echo "run $run: the launch line doesn't start with its time: $line" >&2
    exit 1
  fi
  echo "run $run: ${line#* } exec_to_paint_ms=$((at - started))"
done
