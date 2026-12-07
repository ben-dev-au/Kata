#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Fails if any tracked text file contains a raw direction mark or invisible
# character, which can make code read differently from how it runs. Write
# them as escapes instead (backslash u, then the code point). Allowed: the
# zero-width joiner (U+200D) and tag characters, which emoji sequences need.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 2

# U+00AD, U+061C, U+180E, U+00A0, U+200B, U+200C, U+200E, U+200F, U+2028,
# U+2029, U+202A to U+202E, U+2060 to U+2064, U+2066 to U+2069, U+FEFF.
pattern=$'\xc2[\xa0\xad]|\xd8\x9c|\xe1\xa0\x8e|\xe2\x80[\x8b\x8c\x8e\x8f\xa8-\xae]|\xe2\x81[\xa0-\xa4\xa6-\xa9]|\xef\xbb\xbf'
LC_ALL=C git grep -nIE "$pattern" -- . ':(exclude)LICENSE'
status=$?
case $status in
  0) echo "Invisible characters found (lines above). Write them as escapes." >&2; exit 1 ;;
  1) exit 0 ;;
  *) echo "no-invisibles: git grep failed (status $status)" >&2; exit 2 ;;
esac
