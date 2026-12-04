#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Fails if any tracked text file contains an em dash (U+2014) or an en dash (U+2013).
# Prose in this project uses commas, colons, semicolons or parentheses instead.
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 2

pattern=$'\xe2\x80\x94|\xe2\x80\x93'
# git grep skips only files git itself treats as binary. Exit 1 means no match;
# anything above 1 is an error and must not pass as clean.
LC_ALL=C git grep -nIE "$pattern" -- . ':(exclude)LICENSE'
status=$?
case $status in
  0) echo "Long dashes found (lines above). Use a comma, colon, semicolon or parentheses." >&2; exit 1 ;;
  1) exit 0 ;;
  *) echo "no-dashes: git grep failed (status $status)" >&2; exit 2 ;;
esac
