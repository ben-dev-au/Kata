#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The leak check against a made-up repo: each kind of leak, planted once in
# history and then removed, is found; the made-up data tests use is not.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(mktemp -d)"
trap 'rm -rf "$repo"' EXIT
cd "$repo"
git init -q
git config user.email "maker@project.test"
git config user.name "Maker"
commit() { git add -A && git commit -qm "$1"; }

# What stays: made-up data a test may hold.
mkdir -p src
printf 'const who = "someone@example.com";\nconst path = "/Users/someone/.local/bin/kata";\n' > src/fake.ts
printf '{ "icon": "icons/icon@2x.png", "case": "email@x.com" }\n' > src/cases.json
commit "Made-up data"

# Each leak, added and then removed, so only history holds it.
printf 'reach me at a.person@mailbox.org.\n' > note1.txt
printf 'built in /Users/realname/Projects/x\n' > note2.txt
printf 'built in /home/realname/x\n' > note3.txt
printf 'DEVELOPMENT_TEAM = ABCDE12345;\n' > note4.txt
printf -- '-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n' > note5.txt
printf 'token ghp_%s\n' "$(printf 'a%.0s' {1..36})" > note6.txt
mkdir -p crates/app/gen/apple && printf 'x\n' > crates/app/gen/apple/project.yml
printf '> **For agentic workers:** REQUIRED SUB-SKILL: something\n' > note7.md
printf 'PNG\0\0c2pa.claim\0contentauth\0' > picture.png
commit "Leaks"
git rm -rqf note1.txt note2.txt note3.txt note4.txt note5.txt note6.txt note7.md crates picture.png
commit "Gone again"
printf 'x\n' > later.txt
git add later.txt && git commit -qm "Later

Co-Authored-By: Some Assistant <noreply@assistant.test>"

set +e
out="$("$here/leak-check.sh" "$repo" 2>&1)"
status=$?
set -e
fail=0
expect() {
  if ! grep -q -- "$1" <<<"$out"; then echo "not found: $2"; fail=1; fi
}
expect "a.person@mailbox.org" "an email address"
expect "/Users/realname/" "a Mac home folder"
expect "/home/realname/" "a Linux home folder"
expect "team id" "an Apple team id"
expect "private key" "a private key"
expect "token" "a token"
expect "gen/apple" "a file under gen/apple"
expect "tooling header" "an agentic workers header"
expect "provenance" "an image provenance block"
expect "Co-Authored-By" "a co-author trailer"
for allowed in "someone@example.com" "/Users/someone/" "maker@project.test" "icon@2x.png" "email@x.com"; do
  if grep -q -- "$allowed" <<<"$out"; then echo "flagged made-up or public data: $allowed"; fail=1; fi
done
[ "$status" = 1 ] || { echo "exit $status, not 1"; fail=1; }
[ "$fail" = 0 ] && echo "leak-check tests passed"
exit "$fail"
