#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Before the repo goes public: scans every file it has ever stored (text and
# binary alike, so history, not only today's files) and every commit
# message, for email addresses, home folders, an Apple team id, private keys
# and tokens, files under gen/apple, AI tooling traces and image provenance
# blocks. Prints each hit with its path; changes nothing.
# Pass a repo's folder to scan another (tests); otherwise this one.
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
cd "${1:-$(git rev-parse --show-toplevel)}" || exit 2
python3 -I "$here/leak_check.py"
status=$?
case $status in
  0) exit 0 ;;
  1) echo "Possible leaks (lines above). Rewriting history is the owner's call." >&2; exit 1 ;;
  *) echo "leak-check: the scan couldn't finish (status $status), so it vouches for nothing" >&2; exit 2 ;;
esac
