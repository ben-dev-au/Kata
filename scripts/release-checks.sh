#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Checks a release build before it goes out:
#   release-checks.sh <Kata.dmg or Kata.app> <Kata.ipa> <version> <build> <page folder>
# A disk image is mounted, read-only, and the app inside it checked, and
# the whole image searched: what ships. Both apps carry the version and
# build number, and the Mac app an ad-hoc signature; neither
# build, nor the built page they embed (app/dist), holds a source map or a
# home folder's path, and the page holds no made-up core; the iPhone build
# holds no provisioning profile or team id. The page is checked as built:
# inside the apps it is compressed, where no search can read it. Prints
# each check; fails (1) if any does, and stops (2) if a file can't be read,
# since a search that didn't finish proves nothing, or if the image won't
# detach afterwards.
set -uo pipefail
command -v strings >/dev/null || { echo "release-checks: needs strings (Xcode's command line tools)" >&2; exit 2; }
[ $# = 5 ] || { echo "usage: release-checks.sh <Kata.dmg or Kata.app> <Kata.ipa> <version> <build> <page folder>" >&2; exit 2; }
app="$1" ipa="$2" version="$3" build="$4" page="$5"
work="$(mktemp -d)"
mounted=""
# A mount that won't let go is left, and said, rather than searched by rm;
# what was unpacked beside it goes.
finish() {
  if [ -n "$mounted" ] && ! hdiutil detach -quiet "$mounted" && ! hdiutil detach -quiet -force "$mounted"; then
    rm -rf "$work/ipa"
    echo "release-checks: couldn't detach $mounted; detach it by hand" >&2
    exit 2
  fi
  rm -rf "$work"
}
# The devices an image is attached at, one a line.
devices_of() { # image
  hdiutil info -plist | python3 -I -c 'import plistlib, sys, os
want = os.path.realpath(sys.argv[1])
for image in plistlib.loads(sys.stdin.buffer.read()).get("images", []):
    if os.path.realpath(image.get("image-path", "")) == want:
        print(min(e["dev-entry"] for e in image["system-entities"]))' "$1"
}
# An attach that fails part-way can leave the image attached, unmounted:
# let go of what this attach left, never a copy that was open before.
let_go() { # image, the devices it was attached at before
  local dev
  for dev in $(devices_of "$1"); do
    grep -qxF -- "$dev" <<<"$2" || hdiutil detach -quiet -force "$dev"
  done
}
trap finish EXIT
if [[ "$app" == *.dmg ]]; then
  [ -f "$app" ] || { echo "release-checks: no disk image at $app" >&2; exit 2; }
  mkdir "$work/dmg"
  before="$(devices_of "$app")"
  hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$work/dmg" "$app" || { let_go "$app" "$before"; echo "release-checks: couldn't open the disk image $app" >&2; exit 2; }
  mounted="$work/dmg"
  app="$work/dmg/Kata.app"
fi
# What ships for the Mac: the whole image when given one, else the app.
mac="${mounted:-$app}"
[ -d "$app" ] && [ -f "$ipa" ] && [ -f "$page/index.html" ] || { echo "release-checks: no app at $app, ipa at $ipa or built page at $page" >&2; exit 2; }
unzip -q "$ipa" -d "$work/ipa" || { echo "release-checks: $ipa isn't a zip" >&2; exit 2; }
failed=0
pass() { echo "ok    $1"; }
fail() { echo "FAIL  $1"; failed=1; }
unread() { echo "release-checks: couldn't read all of $1" >&2; exit 2; }
# Whether `where` holds a match for the extended pattern: a match fails the
# check, none passes, and a file grep can't read stops it.
holds() { # pattern, where
  grep -rqaE -- "$1" "$2"
  case $? in 0) return 0 ;; 1) return 1 ;; *) unread "$2" ;; esac
}

# Each app's version and build number: a plist that isn't there, or won't
# read, can't be checked (2); one that reads holds the right ones or not (1).
versions() { # name, plist
  [ -f "$2" ] && /usr/libexec/PlistBuddy -c 'Print' "$2" >/dev/null 2>&1 || unread "$1's Info.plist"
  local shown number
  shown="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$2" 2>/dev/null)"
  number="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$2" 2>/dev/null)"
  [ "$shown" = "$version" ] && pass "$1's version is $version" || fail "$1's version is '$shown', not $version"
  [ "$number" = "$build" ] && pass "$1's build number is $build" || fail "$1's build number is '$number', not $build"
}
versions "the Mac app" "$app/Contents/Info.plist"
shopt -s nullglob; plists=("$work"/ipa/Payload/*.app/Info.plist); shopt -u nullglob
[ "${#plists[@]}" = 1 ] || unread "the iPhone build's Info.plist (found ${#plists[@]})"
versions "the iPhone build" "${plists[0]}"

# Read in full before matching: `grep -q` stops early, and the writer's
# broken pipe would fail the check under pipefail.
signed="$(codesign -dv "$app" 2>&1)"
if codesign --verify --deep --strict "$app" 2>/dev/null && grep -qx 'Signature=adhoc' <<<"$signed"; then
  pass "the Mac app has a valid ad-hoc signature"
else
  fail "the Mac app has no valid ad-hoc signature"
fi

for where in "$mac" "$work/ipa" "$page"; do
  case "$where" in
    "$mac") if [ -n "$mounted" ]; then name="the disk image"; else name="the Mac app"; fi ;;
    "$page") name="the page" ;;
    *) name="the iPhone build" ;;
  esac
  maps="$(find "$where" -name '*.map' | head -3)"
  [ -z "$maps" ] && pass "$name holds no .map file" || fail "$name holds a .map file: $maps"
  # Every file's text, binaries included. Made-up names tests use aren't
  # shipped, so any home folder here is a real one; a search that can't
  # read every file can't vouch for it.
  homes="$("$(dirname "$0")/home-folders.sh" "$where")" || unread "$where"
  [ -z "$homes" ] && pass "$name holds no home folder's path" || fail "$name holds a home folder's path: $(echo $homes)"
  if holds 'kata-made-up-core' "$where"; then fail "$name holds the made-up core"; else pass "$name holds no made-up core"; fi
done

profiles="$(find "$work/ipa" -name '*.mobileprovision' | head -3)"
[ -z "$profiles" ] && pass "the iPhone build holds no provisioning profile" || fail "the iPhone build holds a provisioning profile: $profiles"
if holds 'DEVELOPMENT_TEAM|TeamIdentifier|com\.apple\.developer\.team-identifier' "$work/ipa"; then
  fail "the iPhone build holds a team id"
else
  pass "the iPhone build holds no team id"
fi
exit "$failed"
