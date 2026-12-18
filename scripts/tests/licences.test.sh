#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The licence check against made-up package lists: licences that can ship
# inside AGPL software pass (an OR needs one, an AND needs all), anything
# else is named, our own crates are skipped, and the list it writes is
# stable from run to run.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
fail=0
crate() { printf '{"name":"%s","version":"1.0.0","license":%s,"source":%s}' "$1" "$2" "$3"; }
reg='"registry+https://github.com/rust-lang/crates.io-index"'
rust() { printf '{"packages":[%s]}' "$(IFS=,; echo "$*")" > "$dir/rust.json"; }
js() { printf '%s' "$1" > "$dir/js.json"; }
run() { python3 -I "$here/licences.py" --rust "$dir/rust.json" --js "$dir/js.json" --out "$dir/third-party.md" "$@" 2>&1; }

rust "$(crate alpha '"MIT OR Apache-2.0"' "$reg")" "$(crate beta '"(MIT OR Apache-2.0) AND Unicode-3.0"' "$reg")" \
  "$(crate gamma '"Apache-2.0 WITH LLVM-exception"' "$reg")" "$(crate ours '"AGPL-3.0-or-later"' null)" "$(crate delta '"MIT/Apache-2.0"' "$reg")"
js '{"MIT":[{"name":"epsilon","versions":["1.0.0"]}],"(MPL-2.0 OR Apache-2.0)":[{"name":"zeta","versions":["2.0.0"]}]}'
if ! out="$(run)"; then echo "allowed licences refused: $out"; fail=1; fi
grep -q "alpha" "$dir/third-party.md" || { echo "alpha not listed"; fail=1; }
grep -q "zeta" "$dir/third-party.md" || { echo "zeta not listed"; fail=1; }
grep -q "IBM Plex" "$dir/third-party.md" || { echo "the fonts not listed"; fail=1; }
grep -q "ours" "$dir/third-party.md" && { echo "our own crate listed"; fail=1; }
cp "$dir/third-party.md" "$dir/first.md"
run >/dev/null
cmp -s "$dir/first.md" "$dir/third-party.md" || { echo "the list changed between runs"; fail=1; }
run --check >/dev/null || { echo "--check failed on a current list"; fail=1; }
printf 'stale\n' > "$dir/third-party.md"
run --check >/dev/null && { echo "--check passed a stale list"; fail=1; }

rust "$(crate eta '"GPL-2.0-only"' "$reg")" "$(crate theta '"MIT AND SSPL-1.0"' "$reg")" "$(crate iota null "$reg")"
js '{"BUSL-1.1":[{"name":"kappa","versions":["1.0.0"]}]}'
if out="$(run)"; then echo "refused licences passed"; fail=1; fi
for name in eta theta iota kappa; do
  grep -q "$name" <<<"$out" || { echo "$name not named"; fail=1; }
done

# A malformed expression is refused and named, never a crash.
# (A bracket left open must not swallow the licence after it.)
rust "$(crate lambda '"WITH LLVM-exception"' "$reg")" "$(crate mu '"(MIT SSPL-1.0"' "$reg")" "$(crate nu '"MIT OR (Apache-2.0"' "$reg")"
js '{}'
out="$(run)" && status=0 || status=$?
[ "$status" = 1 ] || { echo "a malformed expression gave status $status, not 1: $out"; fail=1; }
for name in lambda mu nu; do
  grep -q "$name" <<<"$out" || { echo "$name not named"; fail=1; }
done

# A list it can't read is the check failing (2), never "licences to look at" (1).
printf 'not json' > "$dir/rust.json"
out="$(run)" && status=0 || status=$?
[ "$status" = 2 ] || { echo "an unreadable list gave status $status, not 2"; fail=1; }

[ "$fail" = 0 ] && echo "licence tests passed"
exit "$fail"
