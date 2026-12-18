#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# release.sh's refusals, before it builds anything, in a made-up repo: a tag
# that isn't there, or names another commit, stops it, whether the tag is
# lightweight or annotated; one on this commit gets past the tag checks. So
# do a project an earlier run set aside, and a toolchain without llvm-tools.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(mktemp -d)"
trap 'rm -rf "$repo"' EXIT
cd "$repo"
git init -q
git config user.email "maker@project.test"
git config user.name "Maker"
mkdir scripts && cp "$here/release.sh" scripts/
printf '[workspace.package]\nversion = "0.1.0"\n' > Cargo.toml
git add scripts Cargo.toml && git commit -qm "First"
fail=0
refuses() { # what, then the words it should say
  if out="$(scripts/release.sh v0.1.0 2>&1)"; then echo "built with $1"; fail=1
  elif ! grep -q -- "$2" <<<"$out"; then echo "didn't say why for $1: $out"; fail=1; fi
}
refuses "no tag" "no tag v0.1.0"
git tag v0.1.0
git commit -q --allow-empty -m "Later"
refuses "a tag on another commit" "v0.1.0 isn't this commit"
# Every Tauri config that builds the page builds it in app mode, which
# leaves the made-up core out (the bundle config replaces the main one's).
for config in "$here"/../crates/kata-app/tauri*.json; do
  if grep -q '"beforeBuildCommand"' "$config" && ! grep -q -- 'build --mode app' "$config"; then
    echo "$(basename "$config") builds the page without --mode app"; fail=1
  fi
done

# A project an earlier run set aside, and never put back, is never lost.
git tag -f v0.1.0 >/dev/null
printf 'target/\nrelease/\n' > .gitignore && git add .gitignore && git commit -qm "Ignore builds" && git tag -f v0.1.0 >/dev/null
mkdir -p target/release-build/gen-apple-before-release crates/kata-app/gen/apple
printf 'mine\n' > target/release-build/gen-apple-before-release/project.yml
mkdir -p release/0.1.0 && printf 'earlier\n' > release/0.1.0/Kata.dmg
refuses "a project set aside by an earlier run" "set aside by an earlier run"
[ -f release/0.1.0/Kata.dmg ] || { echo "the refusal deleted the earlier release first"; fail=1; }
[ -f target/release-build/gen-apple-before-release/project.yml ] || { echo "the set-aside project was lost"; fail=1; }

# An annotated tag is checked by the commit it names, as a lightweight one
# is: on this commit it reaches the set-aside refusal, past the tag checks.
git tag -d v0.1.0 >/dev/null && git tag -a v0.1.0 -m "Release 0.1.0"
refuses "an annotated tag on this commit (then the set-aside project)" "set aside by an earlier run"

# On Xcode 27 the iPhone build needs llvm-objcopy from rustup's llvm-tools,
# found where the Rust toolchain's own host keeps it (as swift-rs looks,
# which isn't the shell's machine under Rosetta). Without it the release
# stops before it deletes or builds anything; with it, it goes on.
rm -rf target/release-build/gen-apple-before-release
mkdir -p target/shim target/sysroot/lib/rustlib/made-up-host/bin
printf '#!/usr/bin/env bash\ncase "$1" in -vV) echo "host: made-up-host" ;; *) echo "%s/target/sysroot" ;; esac\n' "$PWD" > target/shim/rustc && chmod +x target/shim/rustc
PATH="$PWD/target/shim:$PATH" refuses "no llvm-tools" "rustup component add llvm-tools"
[ -f release/0.1.0/Kata.dmg ] || { echo "the llvm-tools refusal deleted the earlier release first"; fail=1; }
printf '#!/bin/sh\n' > target/sysroot/lib/rustlib/made-up-host/bin/llvm-objcopy && chmod +x target/sysroot/lib/rustlib/made-up-host/bin/llvm-objcopy
said="$(PATH="$PWD/target/shim:$PATH" scripts/release.sh v0.1.0 2>&1 || true)"
if grep -q "rustup component add llvm-tools" <<<"$said"; then echo "refused with llvm-tools in the toolchain's own place: $said"; fail=1; fi
git commit -q --allow-empty -m "Later still"
refuses "an annotated tag on another commit" "v0.1.0 isn't this commit"

checked=0
for config in "$here"/../crates/kata-app/tauri*.json; do [ -f "$config" ] && checked=$((checked + 1)); done
[ "$checked" -ge 2 ] || { echo "found $checked Tauri configs to check, expected at least 2"; fail=1; }

[ "$fail" = 0 ] && echo "release tests passed"
exit "$fail"
