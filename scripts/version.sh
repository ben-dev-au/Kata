#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Sets Kata's version before a release is tagged:
#   scripts/version.sh 1.0.0        (or a candidate, 1.0.0-rc.1)
# Writes it into the workspace's Cargo.toml, app/package.json and the Tauri
# config, refreshes Cargo.lock, and commits "Version <version>". Tauri's
# version becomes Apple's short version, which takes digits only, so a
# candidate's number is left out there; release.sh puts it in the build
# number. Refuses a malformed version or a tree with changes.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
version="${1:-}"
if ! [[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-rc\.[1-9][0-9]*)?$ ]]; then
  echo "version: give a version like 1.0.0 or 1.0.0-rc.1, not '$version'" >&2
  exit 2
fi
if [ -n "$(git status --porcelain)" ]; then
  echo "version: the tree has changes; commit or set them aside first" >&2
  exit 2
fi
plain="${version%%-*}"
# Each file's first version line only, so the rest of its layout stays.
python3 -I - "$version" "$plain" <<'PY'
import re, sys
version, plain = sys.argv[1], sys.argv[2]
def put(path, pattern, value):
    text = open(path, encoding="utf-8").read()
    new, n = re.subn(pattern, lambda m: m.group(1) + value + m.group(2), text, count=1, flags=re.M | re.S)
    if n != 1:
        sys.exit(f"version: no version line in {path}")
    open(path, "w", encoding="utf-8").write(new)
put("Cargo.toml", r'(\[workspace\.package\][^\[]*?^version = ")[^"]*(")', version)
put("app/package.json", r'(^  "version": ")[^"]*(")', version)
put("crates/kata-app/tauri.conf.json", r'(^  "version": ")[^"]*(")', plain)
PY
cargo update --workspace --offline --quiet
git add Cargo.toml Cargo.lock app/package.json crates/kata-app/tauri.conf.json
git commit -qm "Version $version"
echo "Version $version committed. Tag it: git tag v$version"
