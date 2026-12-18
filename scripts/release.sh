#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds a release from a tagged version and checks it:
#   scripts/release.sh v1.0.0        (or a candidate, v1.0.0-rc.1)
# Run scripts/version.sh first, then tag that commit; this refuses a tree
# with changes, a tag that isn't on this commit, or one that disagrees with
# the workspace's version. Writes release/<version>/:
# the Mac app's .dmg (ad-hoc signed) and an unsigned iPhone .ipa for
# SideStore, then runs release-checks.sh on both.
set -euo pipefail
root="$(git rev-parse --show-toplevel)"
cd "$root"
tag="${1:-}"
version="${tag#v}"
[[ "$tag" == v* && "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$ ]] || { echo "release: give a tag like v1.0.0 or v1.0.0-rc.1" >&2; exit 2; }
[ -z "$(git status --porcelain)" ] || { echo "release: the tree has changes" >&2; exit 2; }
tagged="$(git rev-parse -q --verify "refs/tags/$tag^{commit}" || true)"
[ -n "$tagged" ] || { echo "release: no tag $tag (tag this commit first)" >&2; exit 2; }
[ "$tagged" = "$(git rev-parse HEAD)" ] || { echo "release: $tag isn't this commit (check out $tag first)" >&2; exit 2; }
ours="$(sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
[ "$ours" = "$version" ] || { echo "release: the workspace says $ours, the tag $version (run scripts/version.sh $version)" >&2; exit 2; }
plain="${version%%-*}"
# Apple's build number: a candidate's number, or the version itself.
if [[ "$version" == *-rc.* ]]; then build="${version##*-rc.}"; else build="$plain"; fi
# A project an earlier run set aside and never put back (it was stopped
# hard) is the owner's: never build over it. Checked before anything is
# deleted, so a refusal changes nothing.
# Its own target folder, so the remapped build doesn't undo the everyday one.
build_dir="$root/target/release-build"
kept="$build_dir/gen-apple-before-release"
if [ -e "$kept" ]; then
  echo "release: an iPhone project set aside by an earlier run is at $kept; move it back to crates/kata-app/gen/apple (or delete it), then run again" >&2
  exit 2
fi
# On Xcode 27 the iPhone build links the files plugin's Swift half only
# when llvm-objcopy from rustup's llvm-tools is there to make its entry
# point visible; without it the link fails late, so check first. Looked
# for under the toolchain's own host, as swift-rs does (under Rosetta the
# shell's machine isn't it).
sysroot="$(rustc --print sysroot)"
host="$(rustc -vV | sed -n 's/^host: //p')"
objcopy="$sysroot/lib/rustlib/$host/bin/llvm-objcopy"
[ -x "$objcopy" ] || { echo "release: the iPhone build needs llvm-objcopy from rustup (rustup component add llvm-tools)" >&2; exit 2; }
out="$root/release/$version"
rm -rf "$out" && mkdir -p "$out"

# No path from this machine in any binary: the repo, cargo's folder and the
# home folder are written as short names (the last match wins in rustc).
# Passed unit-separated, since a path may hold a space.
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=home$sep--remap-path-prefix=$cargo_home=cargo$sep--remap-path-prefix=$root=kata"
unset RUSTFLAGS
# Built for this Mac, where the paths below look: a target set elsewhere
# would put the bundle under a folder of its own.
unset CARGO_BUILD_TARGET
export CARGO_TARGET_DIR="$build_dir"
tauri="$root/app/node_modules/.bin/tauri"

bundle="$CARGO_TARGET_DIR/app/bundle"
# Only this build's disk image: an earlier version's would be copied too.
rm -rf "$bundle/dmg"

echo "==> the Mac app"
(cd crates/kata-app && "$tauri" build --bundles dmg \
  --config tauri.bundle.conf.json \
  --config "{\"bundle\":{\"macOS\":{\"bundleVersion\":\"$build\"}}}" \
  -- --profile app)
shopt -s nullglob; dmgs=("$bundle"/dmg/*.dmg); shopt -u nullglob
[ "${#dmgs[@]}" -eq 1 ] || { echo "release: expected one .dmg under $bundle/dmg, found ${#dmgs[@]}" >&2; exit 1; }
dmg="$out/$(basename "${dmgs[0]}")"
cp "${dmgs[0]}" "$dmg"

echo "==> the iPhone build"
# Generated afresh, so it carries this version. Built through Tauri's CLI,
# which Xcode's own Rust step asks for its settings, so xcodebuild alone
# can't build it; the build number goes in as a setting, since the build
# writes the project's Info.plist afresh. Unsigned: SideStore signs it on
# the phone. A project already generated here is set aside and put back
# afterwards.
gen="crates/kata-app/gen/apple"
set_aside=""
if [ -e "$gen" ]; then
  set_aside="$kept"  # under target/, git-ignored
  mkdir -p "$CARGO_TARGET_DIR" && mv "$gen" "$set_aside"
fi
put_back() { if [ -n "$set_aside" ]; then rm -rf "$gen" && mv "$set_aside" "$gen"; fi; }
trap put_back EXIT
(cd crates/kata-app && "$tauri" ios init --ci)
(cd crates/kata-app && "$tauri" ios build --ci --no-sign \
  --config "{\"version\":\"$plain\",\"bundle\":{\"iOS\":{\"bundleVersion\":\"$build\"}}}")
shopt -s nullglob
ipas=("$gen"/build/*/*.ipa)
shopt -u nullglob
[ "${#ipas[@]}" -eq 1 ] || { echo "release: expected one .ipa under $gen/build, found ${#ipas[@]}" >&2; exit 1; }
cp "${ipas[0]}" "$out/Kata_${version}.ipa"

echo "==> checks"
# The disk image itself, as it goes out, not the app it was made from.
scripts/release-checks.sh "$dmg" "$out/Kata_${version}.ipa" "$plain" "$build" app/dist
echo "Release $version is in release/$version."
