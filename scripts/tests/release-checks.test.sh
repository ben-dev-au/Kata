#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The release checks against made-up bundles: a clean Mac app (or its disk
# image) and iPhone build pass, each planted fault is named, and a file it
# can't read is the check failing (2), never a pass.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
dir="$(mktemp -d)"
trap 'chmod -R u+rwx "$dir"; rm -rf "$dir"' EXIT
fail=0
# An unsigned program to sign (system ones carry Apple's signature).
printf 'int main(void) { return 0; }\n' | cc -x c - -o "$dir/stub"

app() { # a made-up Mac app at $1 with version $2
  rm -rf "$1" && mkdir -p "$1/Contents/MacOS" "$1/Contents/Resources"
  cat > "$1/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>kata</string>
<key>CFBundleIdentifier</key><string>test.made-up.kata</string>
<key>CFBundleShortVersionString</key><string>$2</string>
<key>CFBundleVersion</key><string>${bv:-3}</string>
</dict></plist>
PLIST
  cp "$dir/stub" "$1/Contents/MacOS/kata"
  printf 'console.log("cards")\n' > "$1/Contents/Resources/app.js"
}
ipa() { # a made-up iPhone build at $1 with version $2, its app also holding file $3 (text $4) if given
  rm -rf "$dir/ipa" "$1" && mkdir -p "$dir/ipa/Payload/Kata.app"
  printf 'binary\n' > "$dir/ipa/Payload/Kata.app/Kata"
  printf '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>%s</string><key>CFBundleVersion</key><string>%s</string></dict></plist>\n' "$2" "${bv:-3}" > "$dir/ipa/Payload/Kata.app/Info.plist"
  [ -n "${3:-}" ] && printf '%s\n' "${4:-x}" > "$dir/ipa/Payload/Kata.app/$3"
  (cd "$dir/ipa" && zip -qr "$1" Payload)
}
page() { # the built page both apps embed
  rm -rf "$dir/page" && mkdir -p "$dir/page/assets"
  printf '<!doctype html><script src="assets/index.js"></script>\n' > "$dir/page/index.html"
  printf 'console.log("cards")\n' > "$dir/page/assets/index.js"
}
check() { "$here/release-checks.sh" "$@" 2>&1; }
expect_fail() { # what, then the output it should name
  if out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")"; then echo "passed with $1"; fail=1
  elif ! grep -q -- "$2" <<<"$out"; then echo "didn't name $1: $out"; fail=1; fi
}

app "$dir/Kata.app" 0.1.0 && codesign -fs - "$dir/Kata.app" 2>/dev/null
ipa "$dir/Kata.ipa" 0.1.0
page
out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" || { echo "a clean build failed: $out"; fail=1; }
# A web address's path, or prose after a path, is no home folder; nor is a
# CI machine's (a library built on GitHub's runners keeps its paths).
printf 'fetch("https://api.example/users/octocat/repos"); fetch("https://api.example/home/feed/"); fetch("/users/1/"); see /home/x and/or /home/runner/.cargo/x /Users/runner/work/x\n' >> "$dir/page/assets/index.js"
out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" || { echo "a web address or prose failed the build: $out"; fail=1; }
# A package built on a public CI runner names that runner's home, no one's.
printf '\0\1/home/runner/.cargo/registry/src/x/lib.rs\0' > "$dir/page/assets/fmt_bg.wasm"
out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" || { echo "a CI runner's path failed the build: $out"; fail=1; }

expect_ok_again() { app "$dir/Kata.app" 0.1.0; codesign -fs - "$dir/Kata.app" 2>/dev/null; ipa "$dir/Kata.ipa" 0.1.0; page; }

app "$dir/Kata.app" 0.0.9 && codesign -fs - "$dir/Kata.app" 2>/dev/null; expect_fail "the wrong version" "version"
expect_ok_again; rm -rf "$dir/Kata.app/Contents/_CodeSignature"; codesign --remove-signature "$dir/Kata.app/Contents/MacOS/kata" 2>/dev/null; expect_fail "no signature" "ad-hoc"
expect_ok_again; printf '{}' > "$dir/Kata.app/Contents/Resources/app.js.map"; codesign -fs - "$dir/Kata.app" 2>/dev/null; expect_fail "a source map" ".map"
expect_ok_again; printf 'at /Users/maker/src/kata\n' >> "$dir/Kata.app/Contents/Resources/app.js"; codesign -fs - "$dir/Kata.app" 2>/dev/null; expect_fail "a home folder" "the Mac app holds a home folder"
expect_ok_again; printf 'kata-made-up-core\n' >> "$dir/Kata.app/Contents/Resources/app.js"; codesign -fs - "$dir/Kata.app" 2>/dev/null; expect_fail "the made-up core" "made-up core"
expect_ok_again; ipa "$dir/Kata.ipa" 0.1.0 embedded.mobileprovision; expect_fail "a provisioning profile" "provisioning"
expect_ok_again; ipa "$dir/Kata.ipa" 0.1.0 Settings.plist "<key>DEVELOPMENT_TEAM</key><string>ABCDE12345</string>"; expect_fail "a team id" "team id"
expect_ok_again; ipa "$dir/Kata.ipa" 0.0.9; expect_fail "the iPhone build's wrong version" "iPhone build's version"
expect_ok_again; printf 'const m = "kata-made-up-core";\n' >> "$dir/page/assets/index.js"; expect_fail "the made-up core in the page" "the page holds the made-up core"
expect_ok_again; printf '{}' > "$dir/page/assets/index.js.map"; expect_fail "a source map in the page" "the page holds a .map"
expect_ok_again; printf 'at /Users/maker/src\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder in the page" "the page holds a home folder"
expect_ok_again; printf 'at /Users/Some Maker/src\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder with a space in its name" "the page holds a home folder"
expect_ok_again; printf '\0\1value/Users/maker/src/lib.rs\0' > "$dir/Kata.app/Contents/Resources/core.bin"; codesign -fs - "$dir/Kata.app" 2>/dev/null; expect_fail "a home folder packed against another string in a binary" "the Mac app holds a home folder"
expect_ok_again; printf 'at /System/Volumes/Data/Users/maker/src\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder under the data volume" "the page holds a home folder"
expect_ok_again; printf 'src: "file://localhost/Users/maker/x"\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder after localhost" "the page holds a home folder"
expect_ok_again; printf 'cc -isystem/home/maker/inc\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder after -isystem" "the page holds a home folder"
expect_ok_again; printf 'src: "file:///Users/maker/src/x"\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder in a file URL" "the page holds a home folder"
expect_ok_again; printf 'cc -I/home/maker/include\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder after a flag" "the page holds a home folder"
expect_ok_again; printf 'at /home/runners/src\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder named only like the runner's" "the page holds a home folder"
expect_ok_again; printf 'HOME=/Users/maker\n' >> "$dir/page/assets/index.js"; expect_fail "a home folder with nothing after it" "the page holds a home folder"
out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 2>&1)" && { echo "passed without the page folder"; fail=1; }
expect_ok_again; printf 'x' > "$dir/page/assets/shut.js"; chmod 000 "$dir/page/assets/shut.js"
out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" && status=0 || status=$?
[ "$status" = 2 ] || { echo "a file it can't read gave status $status, not 2: $out"; fail=1; }
chmod 644 "$dir/page/assets/shut.js"

# The build number (a candidate's, or the version's) in both apps.
expect_ok_again; bv=2 app "$dir/Kata.app" 0.1.0; codesign -fs - "$dir/Kata.app" 2>/dev/null; expect_fail "the Mac app's wrong build number" "the Mac app's build number"
expect_ok_again; bv=2 ipa "$dir/Kata.ipa" 0.1.0; expect_fail "the iPhone build's wrong build number" "the iPhone build's build number"
# An app with no Info.plist can't be checked at all (2), not "wrong version" (1).
expect_ok_again; rm "$dir/Kata.app/Contents/Info.plist"
out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" && status=0 || status=$?
[ "$status" = 2 ] || { echo "a Mac app with no Info.plist gave status $status, not 2: $out"; fail=1; }
expect_ok_again; rm -rf "$dir/ipa" "$dir/Kata.ipa" && mkdir -p "$dir/ipa/Payload/Kata.app" && printf 'binary\n' > "$dir/ipa/Payload/Kata.app/Kata" && (cd "$dir/ipa" && zip -qr "$dir/Kata.ipa" Payload)
out="$(check "$dir/Kata.app" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" && status=0 || status=$?
[ "$status" = 2 ] || { echo "an iPhone build with no Info.plist gave status $status, not 2: $out"; fail=1; }

# Given the disk image, it checks the app inside it, the one that ships.
dmg() { rm -rf "$dir/dmg" "$dir/Kata.dmg" && mkdir "$dir/dmg" && cp -R "$dir/Kata.app" "$dir/dmg/" && hdiutil create -quiet -srcfolder "$dir/dmg" -volname Kata -format UDZO "$dir/Kata.dmg"; }
expect_ok_again; dmg
out="$(check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" || { echo "a clean disk image failed: $out"; fail=1; }
app "$dir/Kata.app" 0.0.9 && codesign -fs - "$dir/Kata.app" 2>/dev/null; dmg; expect_ok_again
out="$(check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" && { echo "a disk image holding the wrong version passed"; fail=1; }
grep -q "the Mac app's version is '0.0.9'" <<<"$out" || { echo "the disk image's app wasn't the one checked: $out"; fail=1; }
# Everything in the image ships, not only the app.
expect_ok_again; dmg; rm -rf "$dir/Kata.dmg"; printf 'from /Users/maker/x\n' > "$dir/dmg/.background.txt"; hdiutil create -quiet -srcfolder "$dir/dmg" -volname Kata -format UDZO "$dir/Kata.dmg"
out="$(check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page")" && { echo "a home folder beside the app in the image passed"; fail=1; }
grep -q "the disk image holds a home folder" <<<"$out" || { echo "the image's other files weren't searched, or not named: $out"; fail=1; }
[ -z "$(hdiutil info | grep -F "$dir")" ] || { echo "an image was left attached"; fail=1; }
# Images still attached from a file: what a check that went wrong leaves.
attached() { hdiutil info -plist | python3 -I -c 'import plistlib, sys, os
want = os.path.realpath(sys.argv[1])
for image in plistlib.loads(sys.stdin.buffer.read()).get("images", []):
    if os.path.realpath(image.get("image-path", "")) == want:
        print(min(e["dev-entry"] for e in image["system-entities"]))' "$1"; }
# An hdiutil that attaches without mounting, then says it failed; and one
# whose detach never works.
mkdir -p "$dir/fakes" && cat > "$dir/fakes/hdiutil" <<'STUB'
#!/usr/bin/env bash
case "$1:$STUB" in
  attach:half|attach:halfstuck) /usr/bin/hdiutil attach -quiet -nomount "${@: -1}"; exit 1 ;;
  detach:stuck|detach:halfstuck|info:blind) exit 1 ;;
  *) exec /usr/bin/hdiutil "$@" ;;
esac
STUB
chmod +x "$dir/fakes/hdiutil"
expect_ok_again; dmg
out="$(STUB=half PATH="$dir/fakes:$PATH" check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page" 2>&1)" && status=0 || status=$?
[ "$status" = 2 ] || { echo "an image that wouldn't open gave status $status, not 2: $out"; fail=1; }
[ -z "$(attached "$dir/Kata.dmg")" ] || { echo "an image that half opened was left attached"; fail=1; }
for dev in $(attached "$dir/Kata.dmg"); do hdiutil detach -quiet -force "$dev"; done
# The owner's own copy of the image, open before the checks: they stop
# rather than share it, and it stays open.
hdiutil attach -quiet -nomount "$dir/Kata.dmg"
mine="$(attached "$dir/Kata.dmg")"
out="$(check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page" 2>&1)" && status=0 || status=$?
[ "$status" = 2 ] && grep -q "already attached" <<<"$out" || { echo "an image already open gave status $status: $out"; fail=1; }
[ -n "$mine" ] && [ "$(attached "$dir/Kata.dmg")" = "$mine" ] || { echo "the owner's own open image was detached"; fail=1; }
for dev in $(attached "$dir/Kata.dmg"); do hdiutil detach -quiet -force "$dev"; done
# An hdiutil that can't say what's attached: the checks stop before attaching.
out="$(STUB=blind PATH="$dir/fakes:$PATH" check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page" 2>&1)" && status=0 || status=$?
[ "$status" = 2 ] && grep -q "couldn't tell what's attached" <<<"$out" || { echo "an hdiutil that couldn't list gave status $status: $out"; fail=1; }
[ -z "$(attached "$dir/Kata.dmg")" ] || { echo "an image was attached without knowing what was before"; fail=1; }
# A half-open image that won't let go is named, to detach by hand.
out="$(STUB=halfstuck PATH="$dir/fakes:$PATH" check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page" 2>&1)" && status=0 || status=$?
[ "$status" = 2 ] && grep -q "couldn't detach /dev/disk[0-9]*; detach it by hand" <<<"$out" || { echo "a half-open image that wouldn't let go gave status $status: $out"; fail=1; }
for dev in $(attached "$dir/Kata.dmg"); do hdiutil detach -quiet -force "$dev"; done
out="$(STUB=stuck PATH="$dir/fakes:$PATH" check "$dir/Kata.dmg" "$dir/Kata.ipa" 0.1.0 3 "$dir/page" 2>&1)" && status=0 || status=$?
[ "$status" = 2 ] || { echo "an image that wouldn't detach gave status $status, not 2: $out"; fail=1; }
grep -q "detach it by hand" <<<"$out" || { echo "an image that wouldn't detach wasn't said: $out"; fail=1; }
left="$(sed -n 's/.*detach \(.*\); detach it by hand.*/\1/p' <<<"$out")"
[ -n "$left" ] && [ ! -e "$(dirname "$left")/ipa" ] || { echo "an image that wouldn't detach left the unpacked iPhone build behind: $left"; fail=1; }
for dev in $(attached "$dir/Kata.dmg"); do hdiutil detach -quiet -force "$dev"; done
[ -n "$left" ] && rm -rf "$(dirname "$left")"

# The scan itself: a folder it can't read is a failure, never "no home folder".
"$here/home-folders.sh" "$dir/nowhere" >/dev/null 2>&1 && { echo "the home-folder scan passed a folder that isn't there"; fail=1; }
mkdir -p "$dir/scanned" && printf 'at /Users/maker/src
' > "$dir/scanned/a.js"
[ "$("$here/home-folders.sh" "$dir/scanned")" = "/Users/maker/" ] || { echo "the home-folder scan missed a home folder"; fail=1; }
# A web address ends at a character no web address holds, so a home folder
# packed after one is still found; one inside a web address is not.
for cut in '}' '{' '|' '\\' '^' '<' '>'; do
  mkdir -p "$dir/packed" && printf 'see https://a.test/p%s/Users/maker/s\n' "$cut" > "$dir/packed/a.js"
  [ "$("$here/home-folders.sh" "$dir/packed")" = "/Users/maker/" ] || { echo "the home-folder scan missed a home folder after $cut in a web address"; fail=1; }
done
printf 'see https://a.test/q=1,/Users/maker/s\n' > "$dir/packed/a.js"
[ -z "$("$here/home-folders.sh" "$dir/packed")" ] || { echo "the home-folder scan read a web address's path as a home folder"; fail=1; }
# A step of the scan that fails (here, sorting) fails the scan.
mkdir -p "$dir/badsort" && printf '#!/bin/sh\nexit 3\n' > "$dir/badsort/sort" && chmod +x "$dir/badsort/sort"
PATH="$dir/badsort:$PATH" "$here/home-folders.sh" "$dir/scanned" >/dev/null 2>&1 && status=0 || status=$?
[ "$status" = 2 ] || { echo "a scan whose sorting failed gave status $status, not 2"; fail=1; }
# So does its last step, printing what it found.
mkdir -p "$dir/badsed" && printf '#!/bin/sh\ncase "$1" in -n) exit 3 ;; esac\nexec /usr/bin/sed "$@"\n' > "$dir/badsed/sed" && chmod +x "$dir/badsed/sed"
PATH="$dir/badsed:$PATH" "$here/home-folders.sh" "$dir/scanned" >/dev/null 2>&1 && status=0 || status=$?
[ "$status" = 2 ] || { echo "a scan whose printing failed gave status $status, not 2"; fail=1; }
ln -s "$dir/scanned" "$dir/linked"
[ "$("$here/home-folders.sh" "$dir/linked")" = "/Users/maker/" ] || { echo "the home-folder scan missed a home folder in a folder given by a link"; fail=1; }

[ "$fail" = 0 ] && echo "release check tests passed"
exit "$fail"
