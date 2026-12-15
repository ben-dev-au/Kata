#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Checks a release build before it goes out:
#   release-checks.sh <Kata.app> <Kata.ipa> <version>
# The Mac app carries the version and an ad-hoc signature; neither build
# holds a source map, a home folder's path or the made-up core the screens
# use in a browser; the iPhone build holds no provisioning profile or team
# id. Prints each check; fails if any does.
set -uo pipefail
[ $# = 3 ] || { echo "usage: release-checks.sh <Kata.app> <Kata.ipa> <version>" >&2; exit 2; }
app="$1" ipa="$2" version="$3"
[ -d "$app" ] && [ -f "$ipa" ] || { echo "release-checks: no app at $app or no ipa at $ipa" >&2; exit 2; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
unzip -q "$ipa" -d "$work/ipa" || { echo "release-checks: $ipa isn't a zip" >&2; exit 2; }
failed=0
pass() { echo "ok    $1"; }
fail() { echo "FAIL  $1"; failed=1; }

shown="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist" 2>/dev/null)"
[ "$shown" = "$version" ] && pass "the Mac app's version is $version" || fail "the Mac app's version is '$shown', not $version"

# Read in full before matching: `grep -q` stops early, and the writer's
# broken pipe would fail the check under pipefail.
signed="$(codesign -dv "$app" 2>&1)"
if codesign --verify --deep --strict "$app" 2>/dev/null && grep -qx 'Signature=adhoc' <<<"$signed"; then
  pass "the Mac app has a valid ad-hoc signature"
else
  fail "the Mac app has no valid ad-hoc signature"
fi

for where in "$app" "$work/ipa"; do
  name="$( [ "$where" = "$app" ] && echo "the Mac app" || echo "the iPhone build" )"
  maps="$(find "$where" -name '*.map' | head -3)"
  [ -z "$maps" ] && pass "$name holds no .map file" || fail "$name holds a .map file: $maps"
  # Every file's text, binaries included. Made-up names tests use aren't shipped,
  # so any home folder here is a real one.
  homes="$(find "$where" -type f -exec strings -a {} + 2>/dev/null | grep -oE '(/Users|/home)/[A-Za-z0-9._-]+/' | grep -v '^/Users/Shared/' | sort -u | head -3)"
  [ -z "$homes" ] && pass "$name holds no home folder's path" || fail "$name holds a home folder's path: $(echo $homes)"
  if grep -rqa 'kata-made-up-core' "$where"; then fail "$name holds the made-up core"; else pass "$name holds no made-up core"; fi
done

profiles="$(find "$work/ipa" -name '*.mobileprovision' | head -3)"
[ -z "$profiles" ] && pass "the iPhone build holds no provisioning profile" || fail "the iPhone build holds a provisioning profile: $profiles"
if grep -rqaE 'DEVELOPMENT_TEAM|TeamIdentifier|com\.apple\.developer\.team-identifier' "$work/ipa"; then
  fail "the iPhone build holds a team id"
else
  pass "the iPhone build holds no team id"
fi
exit "$failed"
