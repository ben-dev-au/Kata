#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# release.sh's refusals, before it builds anything, in a made-up repo: a tag
# that isn't there, or names another commit, stops it.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(mktemp -d)"
trap 'rm -rf "$repo"' EXIT
cd "$repo"
git init -q
git config user.email "maker@project.test"
git config user.name "Maker"
mkdir scripts && cp "$here/release.sh" scripts/
printf '[workspace.package]\nversion = "0.1.0"\n' > Cargo.toml
git add -A && git commit -qm "First"
fail=0
refuses() { # what, then the words it should say
  if out="$(scripts/release.sh v0.1.0 2>&1)"; then echo "built with $1"; fail=1
  elif ! grep -q -- "$2" <<<"$out"; then echo "didn't say why for $1: $out"; fail=1; fi
}
refuses "no tag" "no tag v0.1.0"
git tag v0.1.0
git commit -q --allow-empty -m "Later"
refuses "a tag on another commit" "v0.1.0 isn't this commit"
[ "$fail" = 0 ] && echo "release tests passed"
exit "$fail"
