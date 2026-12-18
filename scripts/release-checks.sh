#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Checks a release build before it goes out:
#   release-checks.sh <Kata.app> <Kata.ipa> <version> <page folder>
# Both apps carry the version and the Mac app an ad-hoc signature; neither
# build, nor the built page they embed (app/dist), holds a source map or a
# home folder's path, and the page holds no made-up core; the iPhone build
# holds no provisioning profile or team id. The page is checked as built:
# inside the apps it is compressed, where no search can read it. Prints
# each check; fails (1) if any does, and stops (2) if a file can't be read,
# since a search that didn't finish proves nothing.
set -uo pipefail
command -v strings >/dev/null || { echo "release-checks: needs strings (Xcode's command line tools)" >&2; exit 2; }
[ $# = 4 ] || { echo "usage: release-checks.sh <Kata.app> <Kata.ipa> <version> <page folder>" >&2; exit 2; }
app="$1" ipa="$2" version="$3" page="$4"
[ -d "$app" ] && [ -f "$ipa" ] && [ -f "$page/index.html" ] || { echo "release-checks: no app at $app, ipa at $ipa or built page at $page" >&2; exit 2; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
unzip -q "$ipa" -d "$work/ipa" || { echo "release-checks: $ipa isn't a zip" >&2; exit 2; }
failed=0
pass() { echo "ok    $1"; }
fail() { echo "FAIL  $1"; failed=1; }
unread() { echo "release-checks: couldn't read all of $1" >&2; cat "$work/strings.err" >&2 2>/dev/null; exit 2; }
# Whether `where` holds a match for the extended pattern: a match fails the
# check, none passes, and a file grep can't read stops it.
holds() { # pattern, where
  grep -rqaE -- "$1" "$2"
  case $? in 0) return 0 ;; 1) return 1 ;; *) unread "$2" ;; esac
}

shown="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist" 2>/dev/null)"
[ "$shown" = "$version" ] && pass "the Mac app's version is $version" || fail "the Mac app's version is '$shown', not $version"
phone=""
for plist in "$work"/ipa/Payload/*.app/Info.plist; do
  [ -f "$plist" ] && phone="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$plist" 2>/dev/null)"
done
[ "$phone" = "$version" ] && pass "the iPhone build's version is $version" || fail "the iPhone build's version is '$phone', not $version"

# Read in full before matching: `grep -q` stops early, and the writer's
# broken pipe would fail the check under pipefail.
signed="$(codesign -dv "$app" 2>&1)"
if codesign --verify --deep --strict "$app" 2>/dev/null && grep -qx 'Signature=adhoc' <<<"$signed"; then
  pass "the Mac app has a valid ad-hoc signature"
else
  fail "the Mac app has no valid ad-hoc signature"
fi

for where in "$app" "$work/ipa" "$page"; do
  case "$where" in
    "$app") name="the Mac app" ;;
    "$page") name="the page" ;;
    *) name="the iPhone build" ;;
  esac
  maps="$(find "$where" -name '*.map' | head -3)"
  [ -z "$maps" ] && pass "$name holds no .map file" || fail "$name holds a .map file: $maps"
  # Every file's text, binaries included. Made-up names tests use aren't shipped,
  # so any home folder here is a real one.
  # A home folder starts a path (not mid-way through a web address's path,
  # but after `file://` or a flag like `-I`). Only a Mac's names hold spaces.
  start='(^|[^A-Za-z0-9._~/-]|//|-[A-Za-z])'
  # A name ends at a slash, or at the end of its string (a HOME setting).
  find "$where" -type f -exec strings -a {} + > "$work/strings" 2>"$work/strings.err" || unread "$where"
  homes="$(grep -oE -e "$start/[Uu][Ss][Ee][Rr][Ss]/[A-Za-z0-9._-]+(/|$)" -e "$start/[Hh][Oo][Mm][Ee]/[A-Za-z0-9._-]+(/|$)" -e "$start/Users/[A-Za-z0-9._-]+( [A-Za-z0-9._-]+)+(/|$)" "$work/strings" \
    | grep -oiE '/(users|home)/.*' | grep -viE '^/users/shared(/|$)' | sort -u | head -3)"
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
