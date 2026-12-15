#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Every third-party crate and JavaScript package the apps ship must have a
# licence that can go inside AGPL software, and docs/third-party.md must
# list them as they are now. `scripts/licences.sh --write` rewrites the list.
# (cargo deny, run by check.sh, also checks the crates against deny.toml.)
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cd "$(git rev-parse --show-toplevel)" || exit 2
mode="--check"
[ "${1:-}" = "--write" ] && mode=""
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Every platform's crates, so the list doesn't depend on the machine.
if ! cargo metadata --format-version 1 --locked > "$work/rust.json" 2> "$work/err"; then
  cat "$work/err" >&2
  echo "licences: cargo couldn't list the crates (offline with some not downloaded?)" >&2
  exit 2
fi
if ! pnpm -C app licenses list --prod --json > "$work/js.json" 2> "$work/err"; then
  cat "$work/err" >&2
  echo "licences: pnpm couldn't list the app's packages" >&2
  exit 2
fi
python3 -I "$here/licences.py" --rust "$work/rust.json" --js "$work/js.json" --out docs/third-party.md $mode
status=$?
case $status in
  0) exit 0 ;;
  1) echo "Licences to look at, or a list to rewrite (lines above)." >&2; exit 1 ;;
  *) echo "licences: the check itself failed (status $status)" >&2; exit 2 ;;
esac
