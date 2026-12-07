#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Fails if any tracked text file contains a raw direction mark or invisible
# character, which can make code read differently from how it runs. Write
# them as escapes (‮). The zero-width joiner (U+200D) is allowed: emoji
# sequences need it.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 2

# U+00A0, U+200B, U+200C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069, U+FEFF.
pattern=$'\xc2\xa0|\xe2\x80[\x8b\x8c\x8e\x8f\xaa-\xae]|\xe2\x81[\xa6-\xa9]|\xef\xbb\xbf'
LC_ALL=C git grep -nIE "$pattern" -- . ':(exclude)LICENSE'
status=$?
case $status in
  0) echo "Invisible characters found (lines above). Write them as escapes." >&2; exit 1 ;;
  1) exit 0 ;;
  *) echo "no-invisibles: git grep failed (status $status)" >&2; exit 2 ;;
esac
