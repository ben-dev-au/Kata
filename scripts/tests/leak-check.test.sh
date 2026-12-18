#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The leak check against a made-up repo: each kind of leak, planted once in
# history and then removed, is found; the made-up data tests use is not. A
# scan that can't finish (an object git can't give, an archive or member
# too large or that won't unpack, a shallow clone) fails (2), never passes.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(mktemp -d)"
other="$(mktemp -d)"
trap 'rm -rf "$repo" "$other"' EXIT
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
printf 'open file://%s/urlname/x and -I%s/flagname/include\n' "$home" "$home" > note14.txt
printf 'file://localhost%s/lhname/x vscode://file%s/vsname/x -isystem%s/sysname/inc /var/home/varname/x my-a/home/hyphenname/x\n' "$home" "$home" "$home" > note16.txt
printf 'C:\\Users\\winname\\x\n' > note10.txt
printf '<key>teamID</key>\n\t<string>ABCDE12345</string>\n' > note11.plist
printf 'wide' | iconv -f UTF-8 -t UTF-16 > note12.txt
printf 'reach me at wide.person%s%s\n' "$at" "$mail" | iconv -f UTF-8 -t UTF-16 >> note12.txt
mkdir -p zipped && { for _ in $(seq 200); do echo "filler, so the file is deflated"; done; printf 'reach me at zipped.person%s%s\n' "$at" "$mail"; } > zipped/inside.txt
(cd zipped && zip -q ../note13.zip inside.txt) && rm -r zipped
# A modern Anki package keeps its collection zstd-compressed inside the zip.
{ for _ in $(seq 200); do echo "filler, so the member is compressed"; done; printf 'reach me at packed.person%s%s\n' "$at" "$mail"; } | python3 -I -c 'import sys, compression.zstd as z; sys.stdout.buffer.write(z.compress(sys.stdin.buffer.read()))' > collection.anki21b
zip -q note15.apkg collection.anki21b && rm collection.anki21b
# Two zstd frames back to back, the address in the second, written so its
# compressed bytes never hold it whole (its halves come first).
python3 -I -c 'import sys, compression.zstd as z; sys.stdout.buffer.write(z.compress(b"filler") + z.compress(sys.argv[1].encode()))' "second.person, then $mail; second.person$at$mail" > note17.zst
# A skippable frame first (zstd allows one anywhere), then the real one.
python3 -I -c 'import sys, struct, compression.zstd as z; sys.stdout.buffer.write(struct.pack("<II", 0x184D2A50, 4) + b"skip" + z.compress(sys.argv[1].encode()))' "skipped.person, then $mail; skipped.person$at$mail" > note18.zst
mkdir -p scripts && printf 'listed.person%s%s\n' "$at" "$mail" > scripts/leak-check-allow.txt
# The check's own source, as it is now, is scanned like any of our files:
# its comments and examples must not read as a leak.
cp "$here/leak_check.py" "$here/leak-check.sh" scripts/
commit "Leaks"
git rm -rqf note1.txt note2.txt note3.txt note4.txt note5.txt note6.txt note7.md crates picture.png note8.txt note9.txt note10.txt note11.plist note12.txt note13.zip note14.txt note15.apkg note16.txt note17.zst note18.zst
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
# A Python that can't read zstd fails the scan, never skips what follows
# it in a package.
set +e
said="$(cd "$repo" && python3 -I -c 'import sys, runpy; sys.modules["compression.zstd"] = None; runpy.run_path(sys.argv[1], run_name="__main__")' "$here/leak_check.py" 2>&1 >/dev/null)"
without_zstd=$?
set -e
[ "$without_zstd" = 2 ] || { echo "without zstd the scan ended $without_zstd, not 2 (failed)"; fail=1; }
grep -q "needs Python 3.14" <<<"$said" || { echo "without zstd the scan failed for another reason: $said"; fail=1; }
if grep -qE '^scripts/leak[-_]check\.(py|sh):' <<<"$out"; then echo "the check flags its own source: $(grep -E '^scripts/leak[-_]check\.(py|sh):' <<<"$out")"; fail=1; fi
expect() {
  if ! grep -q -- "$1" <<<"$out"; then echo "not found: $2"; fail=1; fi
}
expect "a.person$at$mail" "an email address"
expect "$home/realname" "a Mac home folder"
expect "Real Name" "a home folder with a space"
expect "$home/barename" "a home folder with no slash after"
expect "winname" "a Windows home folder"
expect "urlname" "a home folder in a file URL"
expect "packed.person$at$mail" "an address in a zstd member of a package"
expect "flagname" "a home folder after a compiler flag"
expect "lhname" "a home folder in a file URL naming localhost"
expect "vsname" "a home folder in an editor's file URL"
expect "sysname" "a home folder after -isystem"
expect "varname" "a home folder under /var/home"
expect "note11.plist: an Apple team id" "a team id in a plist"
expect "wide.person$at$mail" "an address in UTF-16 text"
expect "note13.zip: an email address: zipped.person$at$mail" "an address inside a zip"
expect "second.person$at$mail" "an address in a second zstd frame"
expect "skipped.person$at$mail" "an address after a skippable zstd frame"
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
for allowed in "someone@example.com" "/Users/someone/" "maker@project.test" "icon@2x.png" "email@x.com" "hyphenname"; do
  if grep -q -- "$allowed" <<<"$out"; then echo "flagged made-up or public data: $allowed"; fail=1; fi
done
[ "$status" = 1 ] || { echo "exit $status, not 1"; fail=1; }

# A repo of its own for each scan that can't finish.
fresh() { rm -rf "$other" && mkdir "$other" && git -C "$other" init -q && git -C "$other" config user.email "maker@project.test" && git -C "$other" config user.name "Maker"; }
ends() { # what, the status the scan should end with, the words it should say, then a PATH to use if given
  set +e
  said="$(PATH="${4:-$PATH}" "$here/leak-check.sh" "$other" 2>&1)"
  ended=$?
  set -e
  [ "$ended" = "$2" ] || { echo "$1 ended the scan $ended, not $2: $said"; fail=1; }
  grep -q -- "$3" <<<"$said" || { echo "$1 stopped the scan for another reason: $said"; fail=1; }
}
# A git whose object reader stops at once, as one that crashed would.
fresh
printf 'kept\n' > "$other/kept.txt"
git -C "$other" add kept.txt && git -C "$other" commit -qm "A file"
mkdir -p "$other.bin"
real="$(command -v git)"
printf '#!/usr/bin/env bash\n[ "$1 $2" = "cat-file --batch" ] && exit 1\nexec "%s" "$@"\n' "$real" > "$other.bin/git"
chmod +x "$other.bin/git"
ends "a git that stops giving objects" 2 "git gave no object" "$other.bin:$PATH"
rm -rf "$other.bin"
# Each member under the per-member limit, all of them together far past
# what a scan holds at once.
fresh
python3 -I -c 'import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
    for n in range(5):
        z.writestr(f"part{n}.bin", bytes(60 * 1024 * 1024))' "$other/many.zip"
git -C "$other" add many.zip && git -C "$other" commit -qm "An archive"
ends "an archive too large to read whole" 2 "unpacks past"
# One member, or one zstd frame, past what a member may unpack to.
fresh
python3 -I -c 'import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("big.bin", bytes(65 * 1024 * 1024))' "$other/big.zip"
git -C "$other" add big.zip && git -C "$other" commit -qm "A big member"
ends "a zip member too large to read" 2 "big.zip: a zip member unpacks past"
fresh
python3 -I -c 'import sys, compression.zstd as z; open(sys.argv[1], "wb").write(z.compress(bytes(65 * 1024 * 1024)))' "$other/big.zst"
git -C "$other" add big.zst && git -C "$other" commit -qm "A big frame"
ends "a zstd frame too large to read" 2 "big.zst: a zstd frame unpacks past"
# Data that says it is zstd, or a zip member Python can't open (here one
# marked as encrypted), can't be vouched for.
fresh
printf '\x28\xb5\x2f\xfdnot really zstd' > "$other/broken.zst"
git -C "$other" add broken.zst && git -C "$other" commit -qm "Broken zstd"
ends "zstd data that won't unpack" 2 "broken.zst: zstd data that won't unpack"
fresh
python3 -I -c 'import sys, zipfile, io
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("text.txt", b"words that deflate, words that deflate, " * 50)
data = bytearray(out.getvalue())
start = 30 + len("text.txt")  # the member data, after its local header
for i in range(start, start + 8):
    data[i] ^= 0xFF
open(sys.argv[1], "wb").write(bytes(data))' "$other/bad.zip"
git -C "$other" add bad.zip && git -C "$other" commit -qm "A corrupt member"
ends "a corrupt zip member" 2 "bad.zip: a zip member that won't unpack"
fresh
python3 -I -c 'import sys, zipfile, io
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_STORED) as z:
    z.writestr("locked.txt", b"inside")
data = bytearray(out.getvalue())
data[6] |= 1  # the local header: encrypted
central = data.find(b"PK")
data[central + 8] |= 1  # and the central directory
open(sys.argv[1], "wb").write(bytes(data))' "$other/locked.zip"
git -C "$other" add locked.zip && git -C "$other" commit -qm "A locked member"
ends "a zip member Python can't open" 2 "locked.zip: a zip member that won't unpack"
# A shallow clone holds only part of the history.
rm -rf "$other" && git clone -q --depth 1 "file://$repo" "$other"
ends "a shallow clone" 2 "only part of the history"
# An address cut in two at a zstd frame's end, as a streaming writer can.
fresh
python3 -I -c 'import sys, compression.zstd as z; sys.stdout.buffer.write(z.compress(sys.argv[1].encode()) + z.compress(sys.argv[2].encode()))' "cut.person$at" "$mail and more" > "$other/cut.zst"
git -C "$other" add cut.zst && git -C "$other" commit -qm "An address across two frames"
ends "an address across two zstd frames" 1 "cut.person$at$mail"
# The same picture stored under a text name as well: git names it once,
# by whichever path it meets first, so the picture is known by its bytes.
fresh
printf '\x89PNG\r\n\x1a\n\0c2pa.claim\0' > "$other/a-copy.txt" && cp "$other/a-copy.txt" "$other/z.png"
git -C "$other" add a-copy.txt z.png && git -C "$other" commit -qm "One picture at two paths"
ends "a picture also stored under a text name" 1 "a-copy.txt: a provenance block"
# A drawing whose maker wrote a comment and a doctype before the drawing.
fresh
printf '<?xml version="1.0"?>\n<!-- Generator: Some Drawing App -->\n<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "x">\n<svg xmlns="x"><metadata>c2pa</metadata></svg>\n' > "$other/a-drawing.txt" && cp "$other/a-drawing.txt" "$other/z.svg"
git -C "$other" add a-drawing.txt z.svg && git -C "$other" commit -qm "One drawing at two paths"
ends "a drawing also stored under a text name" 1 "a-drawing.txt: a provenance block"
# Text with a drawing inside it, and a message naming both, are no drawing.
fresh
printf '<script>\n// Inline <svg> icons have their C2PA blocks stripped.\n</script>\n<svg viewBox="0 0 1 1"></svg>\n' > "$other/Icon.svelte"
git -C "$other" add Icon.svelte && git -C "$other" commit -qm "Strip the C2PA block from the <svg> logo"
ends "text with an inline drawing that mentions C2PA" 0 ""
# A page that opens with many comments, and isn't a drawing, is read in
# a moment: the opening is stepped over once, never tried every way. And
# one whose comment never closes is no drawing (a guard: it can't stall).
fresh
{ for _ in $(seq 40); do echo "<!-- markdownlint-disable MD013 -->"; done; echo "About c2pa."; } > "$other/notes.md"
printf '\n<!-- closed --><!-- never closed, about c2pa\n' > "$other/odd.md"
git -C "$other" add notes.md odd.md && git -C "$other" commit -qm "Notes"
set +e
said="$(cd "$other" && timeout 20 python3 -I -B "$here/leak_check.py" 2>&1)"
ended=$?
set -e
[ "$ended" = 0 ] || { echo "a page that opens with many comments ended $ended (124: still reading after 20 s): $said"; fail=1; }
# The same bytes at a test's path and at another: git names them once,
# by the first path it meets, and the other path is still ours.
fresh
mkdir -p "$other/scripts/tests"
printf 'reach me at shared.person%s%s\n' "$at" "$mail" > "$other/scripts/tests/leak-check.test.sh"
cp "$other/scripts/tests/leak-check.test.sh" "$other/z-notes.txt"
git -C "$other" add scripts z-notes.txt && git -C "$other" commit -qm "One file at a test's path and ours"
ends "bytes at a test's path and at ours" 1 "z-notes.txt: an email address"
# The same, with our copy added only in a merge, under a git set to show
# merges combined: the scan reads paths its own way, whatever git's settings.
fresh
git -C "$other" config log.diffMerges combined
mkdir -p "$other/scripts/tests"
printf 'reach me at merged.person%s%s\n' "$at" "$mail" > "$other/scripts/tests/leak-check.test.sh"
git -C "$other" add scripts && git -C "$other" commit -qm "A test's file"
base="$(git -C "$other" symbolic-ref --short HEAD)"
git -C "$other" checkout -qb side && printf 'side\n' > "$other/side.txt" && git -C "$other" add side.txt && git -C "$other" commit -qm "Side"
git -C "$other" checkout -q "$base" && printf 'main\n' > "$other/main.txt" && git -C "$other" add main.txt && git -C "$other" commit -qm "Main"
git -C "$other" merge -q --no-ff --no-commit side >/dev/null 2>&1
cp "$other/scripts/tests/leak-check.test.sh" "$other/z-notes.txt" && git -C "$other" add z-notes.txt && git -C "$other" commit -qm "Merge, adding our copy"
ends "bytes added in a merge, under combined merges" 1 "z-notes.txt: an email address"
# Wide text cut across two zstd frames: only the first holds its mark.
fresh
python3 -I -c 'import sys, compression.zstd as z
first = "\ufeffwide words ".encode("utf-16-le")
second = sys.argv[1].encode("utf-16-le")
sys.stdout.buffer.write(z.compress(first) + z.compress(second))' "then cut.wide$at$mail" > "$other/wide.zst"
git -C "$other" add wide.zst && git -C "$other" commit -qm "Wide text in two frames"
ends "wide text cut across two zstd frames" 1 "cut.wide$at$mail"
# A picture inside an archive (an Anki package's media) is a picture too.
fresh
python3 -I -c 'import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w") as z:
    z.writestr("0", b"\x89PNG\r\n\x1a\n\0c2pa.claim\0")' "$other/deck.apkg"
git -C "$other" add deck.apkg && git -C "$other" commit -qm "A package with a picture"
ends "a picture inside an archive" 1 "deck.apkg: a provenance block"
# A drawing whose own declarations hold a ], under a text name only.
fresh
printf '<!DOCTYPE svg [ <!ENTITY a "x]y"> <!-- [1] --> ]>\n<svg xmlns="x">c2pa</svg>\n' > "$other/drawing.txt"
git -C "$other" add drawing.txt && git -C "$other" commit -qm "A drawing with declarations"
ends "a drawing whose declarations hold a ]" 1 "drawing.txt: a provenance block"
# Nor does a ]> inside a value, or inside a comment.
fresh
printf '<!DOCTYPE svg [ <!ENTITY a "x]>y"> ]>\n<svg xmlns="x">c2pa</svg>\n' > "$other/drawing.txt"
git -C "$other" add drawing.txt && git -C "$other" commit -qm "A drawing with a value"
ends "a drawing with ]> in a value" 1 "drawing.txt: a provenance block"
fresh
printf "<!DOCTYPE svg [ <!ENTITY a 'x'> <!-- x]>y --> ]>\n<svg xmlns=\"x\">c2pa</svg>\n" > "$other/drawing.txt"
git -C "$other" add drawing.txt && git -C "$other" commit -qm "A drawing with a comment"
ends "a drawing with ]> in a comment" 1 "drawing.txt: a provenance block"
# Nor does a quote in an instruction among them.
fresh
printf "<!DOCTYPE svg [ <?pi it's?> ]>\n<svg xmlns=\"x\">c2pa</svg>\n" > "$other/drawing.txt"
git -C "$other" add drawing.txt && git -C "$other" commit -qm "A drawing with an instruction"
ends "a drawing with a quote in an instruction" 1 "drawing.txt: a provenance block"
[ "$fail" = 0 ] && echo "leak-check tests passed"
exit "$fail"
