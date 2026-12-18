#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The docs link check against made-up folders: good links pass, a broken
# link wrapped around an image or given by reference is still found, an
# emphasised heading's anchor drops the emphasis, a file with a name beyond
# ASCII is read, and a doc or file list it can't read is the check failing
# (2), never "broken links" (1) or a pass.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
dir="$(mktemp -d)"
trap 'chmod -R u+rwx "$dir"; rm -rf "$dir"' EXIT
fail=0
run() { bash "$here/check-docs.sh" "$1" 2>&1; }

mkdir "$dir/good"
printf '# Top\n\n[Back](#top) and ![Logo](logo.png) and [![Logo](logo.png)](other.md)\n\n## _Stressed_ and snake_case\n\n[Here](#stressed-and-snake_case) and [Other][o]\n\n[o]: other.md\n[s]: <with space.md>\n\nA note.[^1]\n\n[^1]: Made up, not a file.\n' > "$dir/good/README.md"
printf '# Spaced\n' > "$dir/good/with space.md"
printf 'png' > "$dir/good/logo.png"
printf '# Other\n' > "$dir/good/other.md"
out="$(run "$dir/good")" || { echo "good links refused: $out"; fail=1; }

mkdir "$dir/wrapped"
printf '[![Logo](logo.png)](missing.md)\n[![Logo](logo.png "Our logo")](titled.md)\n[Guide][g]\n\n[g]: by-reference.md\n' > "$dir/wrapped/README.md"
printf 'png' > "$dir/wrapped/logo.png"
out="$(run "$dir/wrapped")" && status=0 || status=$?
[ "$status" = 1 ] || { echo "a broken link around an image gave status $status, not 1: $out"; fail=1; }
grep -q "missing.md" <<<"$out" || { echo "missing.md not named: $out"; fail=1; }
grep -q "titled.md" <<<"$out" || { echo "titled.md (an image with a title) not named: $out"; fail=1; }
grep -q "by-reference.md" <<<"$out" || { echo "by-reference.md (a reference-style link) not named: $out"; fail=1; }

# Tracked names beyond ASCII are read as they are, not as git quotes them.
mkdir "$dir/named"
git -C "$dir/named" init -q
printf '# Café\n' > "$dir/named/café.md"
printf '[Café](café.md)\n' > "$dir/named/README.md"
git -C "$dir/named" add -A
out="$(run "$dir/named")" || { echo "a name beyond ASCII failed: $out"; fail=1; }

mkdir "$dir/unreadable"
printf '# Shut\n' > "$dir/unreadable/shut.md"
chmod 000 "$dir/unreadable/shut.md"
out="$(run "$dir/unreadable")" && status=0 || status=$?
[ "$status" = 2 ] || { echo "a doc it can't read gave status $status, not 2: $out"; fail=1; }

# A repo whose file list git can't read is the check failing, not a pass over nothing.
mkdir "$dir/no-list"
git -C "$dir/no-list" init -q
printf '[Gone](gone.md)\n' > "$dir/no-list/README.md"
git -C "$dir/no-list" add -A
printf 'not an index' > "$dir/no-list/.git/index"
out="$(run "$dir/no-list")" && status=0 || status=$?
[ "$status" = 2 ] || { echo "a file list git can't read gave status $status, not 2: $out"; fail=1; }

[ "$fail" = 0 ] && echo "check-docs: all cases pass"
exit "$fail"
