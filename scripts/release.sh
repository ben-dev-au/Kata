#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds a release from a tagged version and checks it:
#   scripts/release.sh v1.0.0        (or a candidate, v1.0.0-rc.1)
# Run scripts/version.sh first; this refuses a tree with changes or a tag
# that disagrees with the workspace's version. Writes release/<version>/:
# the Mac app's .dmg (ad-hoc signed) and an unsigned iPhone .ipa for
# SideStore, then runs release-checks.sh on both.
set -euo pipefail
root="$(git rev-parse --show-toplevel)"
cd "$root"
tag="${1:-}"
version="${tag#v}"
[[ "$tag" == v* && "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$ ]] || { echo "release: give a tag like v1.0.0 or v1.0.0-rc.1" >&2; exit 2; }
[ -z "$(git status --porcelain)" ] || { echo "release: the tree has changes" >&2; exit 2; }
ours="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
[ "$ours" = "$version" ] || { echo "release: the workspace says $ours, the tag $version (run scripts/version.sh $version)" >&2; exit 2; }
plain="${version%%-*}"
# Apple's build number: a candidate's number, or the version itself.
if [[ "$version" == *-rc.* ]]; then build="${version##*-rc.}"; else build="$plain"; fi
out="$root/release/$version"
rm -rf "$out" && mkdir -p "$out"

# No path from this machine in any binary: the repo, cargo's folder and the
# home folder are written as short names (the last match wins in rustc).
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
export RUSTFLAGS="--remap-path-prefix=$HOME=home --remap-path-prefix=$cargo_home=cargo --remap-path-prefix=$root=kata"
# Its own target folder, so the remapped build doesn't undo the everyday one.
export CARGO_TARGET_DIR="$root/target/release-build"
tauri="$root/app/node_modules/.bin/tauri"

echo "==> the Mac app"
(cd crates/kata-app && "$tauri" build --bundles dmg \
  --config tauri.bundle.conf.json \
  --config "{\"bundle\":{\"macOS\":{\"bundleVersion\":\"$build\"}}}" \
  -- --profile app)
bundle="$CARGO_TARGET_DIR/app/bundle"
cp "$bundle"/dmg/*.dmg "$out/"
app="$bundle/macos/Kata.app"

echo "==> the iPhone build"
# Generated afresh, so it carries this version; the build number goes into
# its Info.plist. Archived unsigned: SideStore signs it on the phone.
(cd crates/kata-app && rm -rf gen/apple && "$tauri" ios init --ci)
plist="crates/kata-app/gen/apple/kata-app_iOS/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $plain" -c "Set :CFBundleVersion $build" "$plist"
archive="$CARGO_TARGET_DIR/Kata.xcarchive"
rm -rf "$archive"
xcodebuild -quiet -project crates/kata-app/gen/apple/kata-app.xcodeproj -scheme kata-app_iOS \
  -configuration release -sdk iphoneos -destination 'generic/platform=iOS' \
  -archivePath "$archive" archive CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO DEVELOPMENT_TEAM=
payload="$(mktemp -d)"
mkdir "$payload/Payload"
cp -R "$archive/Products/Applications/"*.app "$payload/Payload/"
(cd "$payload" && zip -qr "$out/Kata_${version}.ipa" Payload)
rm -rf "$payload"

echo "==> checks"
scripts/release-checks.sh "$app" "$out/Kata_${version}.ipa" "$plain"
echo "Release $version is in release/$version."
