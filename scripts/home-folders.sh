#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Prints up to three home folders' paths found in the files under the
# folders given, binaries included, even packed against another string;
# prints nothing when there are none. Web addresses are set aside first
# (their paths are no folder). Exact case, as compilers write them; only
# a Mac's names hold spaces. The Mac's shared folder, and a public CI
# runner's home (/home/runner/ or /Users/runner/, named by packages
# built there), are no one's. A name ends at a slash, or at the end of its
# string (a HOME setting).
# A folder or file it can't read fails the scan (status 2), so a missing
# build never reads as a clean one.
#   home-folders.sh <folder>...
set -uo pipefail
[ "$#" -gt 0 ] || { echo "home-folders: give the folders to scan" >&2; exit 2; }
for where in "$@"; do
  [ -d "$where" ] && [ -r "$where" ] || { echo "home-folders: can't read the folder $where" >&2; exit 2; }
done
found="$(find -H "$@" -type f -exec strings -a {} +)" || { echo "home-folders: couldn't read every file under $*" >&2; exit 2; }
printf '%s\n' "$found" \
  | sed -E 's#https?://[^[:space:]"'"'"'`]*##g' \
  | grep -oE -e '/(Users|home)/[A-Za-z0-9._-]+(/|$)' -e '/Users/[A-Za-z0-9._-]+( [A-Za-z0-9._-]+)+(/|$)' \
  | grep -vE '^/(Users/Shared|Users/runner|home/runner)(/|$)' | sort -u | head -3
exit 0
