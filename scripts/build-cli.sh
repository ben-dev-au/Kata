#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds the `kata` command for the app to carry, named with its target as
# Tauri expects a sidecar: crates/kata-app/binaries/kata-<target>. The app
# build runs it (tauri.bundle.conf.json); run it by hand to try the bundle.
set -eu
cd "$(dirname "$0")/.."
host=$(rustc -vV | sed -n 's/^host: //p')
target=${TAURI_ENV_TARGET_TRIPLE:-$host}
case $target in universal-apple-darwin)
    # Decision 147: the Mac release is for Apple silicon; Intel isn't built.
    echo "build-cli.sh: Kata's Mac build is for Apple silicon only; build with --target aarch64-apple-darwin." >&2
    exit 2 ;;
esac
if [ "${TAURI_ENV_DEBUG:-false}" = true ]; then profile=debug; flag=; else profile=release; flag=--release; fi
# Where Cargo writes, as it is told: CARGO_TARGET_DIR, or target/.
dir=${CARGO_TARGET_DIR:-target}
if [ "$target" = "$host" ] && [ -z "${CARGO_BUILD_TARGET:-}" ]; then
    cargo build -p kata-cli --bin kata $flag
    built=$dir/$profile/kata
else
    # A configured target puts the build in its own folder: name it, so the
    # copy below finds this build and not an older one.
    cargo build -p kata-cli --bin kata $flag --target "$target"
    built=$dir/$target/$profile/kata
fi
case $target in *windows*) ext=.exe ;; *) ext= ;; esac
mkdir -p crates/kata-app/binaries
cp "$built$ext" "crates/kata-app/binaries/kata-$target$ext"
