#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds the `kata` command for the app to carry, named with its target as
# Tauri expects a sidecar: crates/kata-app/binaries/kata-<target>. The app
# build runs it (tauri.bundle.conf.json); run it by hand to try the bundle.
set -eu
cd "$(dirname "$0")/.."
host=$(rustc -vV | sed -n 's/^host: //p')
target=${TAURI_ENV_TARGET_TRIPLE:-$host}
if [ "${TAURI_ENV_DEBUG:-false}" = true ]; then profile=debug; flag=; else profile=release; flag=--release; fi
if [ "$target" = "$host" ]; then
    cargo build -p kata-cli --bin kata $flag
    built=target/$profile/kata
else
    cargo build -p kata-cli --bin kata $flag --target "$target"
    built=target/$target/$profile/kata
fi
case $target in *windows*) ext=.exe ;; *) ext= ;; esac
mkdir -p crates/kata-app/binaries
cp "$built$ext" "crates/kata-app/binaries/kata-$target$ext"
