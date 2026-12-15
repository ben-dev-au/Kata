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
# Leaks are built here at run time, so this file never holds one itself.
at="@"; mail="mailbox.org"; home="/Users"

# What stays: made-up data a test may hold.
mkdir -p src
printf 'const who = "someone@example.com";\nconst path = "/Users/someone/.local/bin/kata";\n' > src/fake.ts
printf '{ "icon": "icons/icon@2x.png", "case": "email@x.com" }\n' > src/cases.json
commit "Made-up data"

# Each leak, added and then removed, so only history holds it.
printf 'reach me at a.person%s%s.\n' "$at" "$mail" > note1.txt
printf 'built in %s/realname/Projects/x\n' "$home" > note2.txt
printf 'built in /home/realname/x\n' > note3.txt
printf 'DEVELOPMENT_TEAM = ABCDE12345;\n' > note4.txt
printf -- '-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n' > note5.txt
printf 'token ghp_%s\n' "$(printf 'a%.0s' {1..36})" > note6.txt
mkdir -p crates/app/gen/apple && printf 'x\n' > crates/app/gen/apple/project.yml
printf '> **For agentic workers:** REQUIRED SUB-SKILL: something\n' > note7.md
printf 'PNG\0\0c2pa.claim\0contentauth\0' > picture.png
printf 'cd "%s/Real Name/x"\n' "$home" > note8.txt
printf 'cd %s/barename\n' "$home" > note9.txt
printf 'C:\\Users\\winname\\x\n' > note10.txt
printf '<key>teamID</key>\n\t<string>ABCDE12345</string>\n' > note11.plist
printf 'wide' | iconv -f UTF-8 -t UTF-16 > note12.txt
printf 'reach me at wide.person%s%s\n' "$at" "$mail" | iconv -f UTF-8 -t UTF-16 >> note12.txt
mkdir -p zipped && { for _ in $(seq 200); do echo "filler, so the file is deflated"; done; printf 'reach me at zipped.person%s%s\n' "$at" "$mail"; } > zipped/inside.txt
(cd zipped && zip -q ../note13.zip inside.txt) && rm -r zipped
mkdir -p scripts && printf 'listed.person%s%s\n' "$at" "$mail" > scripts/leak-check-allow.txt
commit "Leaks"
git rm -rqf note1.txt note2.txt note3.txt note4.txt note5.txt note6.txt note7.md crates picture.png note8.txt note9.txt note10.txt note11.plist note12.txt note13.zip
commit "Gone again"
printf 'x\n' > later.txt
git add later.txt && git commit -qm "Later

Co-Authored-By: Some Assistant <noreply@assistant.test>"
printf 'y\n' > later2.txt
git add later2.txt && git commit -qm "Later again

Co-authored-by: Claude <noreply${at}anthropic.com>
Claude-Session: https://claude.ai/code/session_x"
git -c user.email="author.person$at$mail" commit -q --allow-empty -m "By another address"
GIT_COMMITTER_EMAIL="tagger.person$at$mail" git tag -a v0 -m "Tagged; ask tag.body$at$mail"

set +e
out="$("$here/leak-check.sh" "$repo" 2>&1)"
status=$?
set -e
fail=0
expect() {
  if ! grep -q -- "$1" <<<"$out"; then echo "not found: $2"; fail=1; fi
}
expect "a.person$at$mail" "an email address"
expect "$home/realname" "a Mac home folder"
expect "Real Name" "a home folder with a space"
expect "$home/barename" "a home folder with no slash after"
expect "winname" "a Windows home folder"
expect "note11.plist: an Apple team id" "a team id in a plist"
expect "wide.person$at$mail" "an address in UTF-16 text"
expect "note13.zip: an email address: zipped.person$at$mail" "an address inside a zip"
expect "listed.person$at$mail" "a real address in the allow file"
expect "noreply${at}anthropic.com" "an assistant's noreply address"
expect "Co-authored-by" "a lower-case co-author trailer"
expect "Claude-Session" "a session trailer"
expect "author.person$at$mail" "a commit's private author address"
expect "tagger.person$at$mail" "a tagger's address"
expect "tag.body$at$mail" "an address in a tag's message"
expect "/home/realname" "a Linux home folder"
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
