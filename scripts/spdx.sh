#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Fails if a tracked source file has no SPDX licence line in its first three lines.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 2

missing=0
while IFS= read -r -d '' file; do
  if ! head -n 3 "$file" | grep -q "SPDX-License-Identifier"; then
    echo "$file"
    missing=1
  fi
done < <(git ls-files -z -- '*.rs' '*.ts' '*.svelte' '*.css' '*.sh' '*.mjs' '*.js' '*.py')

if [ "$missing" -ne 0 ]; then
  echo "Files above have no SPDX-License-Identifier line near the top." >&2
  exit 1
fi
