#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Fails if any tracked text file contains an em dash (U+2014) or an en dash (U+2013).
# Prose in this project uses commas, colons, semicolons or parentheses instead.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

pattern=$'\xe2\x80\x94|\xe2\x80\x93'
found=0
while IFS= read -r -d '' file; do
  [ "$file" = "LICENSE" ] && continue
  [ -f "$file" ] || continue
  if LC_ALL=C grep -nIE "$pattern" "$file" | sed "s|^|$file:|"; then
    found=1
  fi
done < <(git ls-files -z)

if [ "$found" -ne 0 ]; then
  echo "Long dashes found (lines above). Use a comma, colon, semicolon or parentheses." >&2
  exit 1
fi
