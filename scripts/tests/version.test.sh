#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# version.sh in a made-up repo: it writes one version into the workspace,
# the app's package and the Tauri config (a candidate's number left out
# there, as Apple takes digits only), refreshes the lock, and commits; it
# refuses a malformed version and a tree with changes.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(mktemp -d)"
log="$(mktemp)"
trap 'rm -rf "$repo" "$log"' EXIT
cd "$repo"
git init -q && git config user.email "maker@project.test" && git config user.name "Maker"
mkdir -p crates/one/src crates/kata-app app scripts
printf '[workspace]\nmembers = ["crates/one"]\nresolver = "3"\n\n[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n' > Cargo.toml
printf '[package]\nname = "one"\nversion.workspace = true\nedition.workspace = true\n' > crates/one/Cargo.toml
: > crates/one/src/lib.rs
printf '{\n  "name": "app",\n  "version": "0.1.0",\n  "private": true\n}\n' > app/package.json
printf '{\n  "productName": "Kata",\n  "version": "0.1.0",\n  "build": { "devUrl": "http://localhost:1420" }\n}\n' > crates/kata-app/tauri.conf.json
cargo generate-lockfile --offline -q
git add -A && git commit -qm "Start"
fail=0
v() { "$here/version.sh" "$@" > "$log" 2>&1; }

v 1.2.0-rc.3 || { echo "a candidate was refused: $(cat "$log")"; fail=1; }
grep -q '^version = "1.2.0-rc.3"' Cargo.toml || { echo "the workspace wasn't written"; fail=1; }
grep -q '"version": "1.2.0-rc.3"' app/package.json || { echo "the package wasn't written"; fail=1; }
grep -q '"version": "1.2.0",' crates/kata-app/tauri.conf.json || { echo "Tauri didn't get the digits-only version"; fail=1; }
grep -q '"build": { "devUrl"' crates/kata-app/tauri.conf.json || { echo "the Tauri config's layout changed"; fail=1; }
grep -A1 'name = "one"' Cargo.lock | grep -q '1.2.0-rc.3' || { echo "the lock wasn't refreshed"; fail=1; }
[ "$(git log -1 --pretty=%s)" = "Version 1.2.0-rc.3" ] || { echo "not committed"; fail=1; }
[ -z "$(git status --porcelain)" ] || { echo "left changes: $(git status --porcelain)"; fail=1; }

v 1.2.0 || { echo "a release was refused"; fail=1; }
grep -q '"version": "1.2.0"' app/package.json || { echo "the release wasn't written"; fail=1; }

for bad in 1.2 v1.3.0 1.3.0-beta.1 "1.3.0 "; do
  if v "$bad"; then echo "accepted '$bad'"; fail=1; fi
done
printf 'x' >> crates/one/src/lib.rs
if v 1.4.0; then echo "accepted a tree with changes"; fail=1; fi
grep -q '"version": "1.2.0"' app/package.json || { echo "a refusal still wrote"; fail=1; }

[ "$fail" = 0 ] && echo "version tests passed"
exit "$fail"
