#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The single "is everything green" command. Stops at the first failure.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

# Look for the tools the steps need before running any, so a missing one
# is named at once, not after the long steps have run.
need() {
  command -v "$1" >/dev/null || { echo "Missing $1. Install it with: $2" >&2; exit 1; }
}
need cargo-deny "cargo install --locked cargo-deny"
need pnpm "corepack enable pnpm (or see pnpm.io/installation)"
# The leak check reads zstd (inside Anki packages), new in Python 3.14.
python3 -c 'import sys; sys.exit(sys.version_info < (3, 14))' \
  || { echo "The checks need Python 3.14 or later (python3 is $(python3 -V 2>&1)): see python.org/downloads" >&2; exit 1; }

echo "==> cargo fmt"
cargo fmt --all --check
echo "==> cargo clippy"
cargo clippy --workspace --all-targets -- -D warnings
echo "==> the iPhone build"
# Phones have no menus or window calls; this catches one used unguarded.
if [ "$(uname)" = Darwin ]; then
  rustup target list --installed | grep -qx aarch64-apple-ios-sim \
    || { echo "Missing the iPhone simulator target. Install it with: rustup target add aarch64-apple-ios-sim" >&2; exit 1; }
  xcrun --sdk iphonesimulator --show-sdk-path >/dev/null 2>&1 \
    || { echo "The iPhone build needs Xcode (not only its command line tools): install it from the App Store." >&2; exit 1; }
  cargo clippy -p kata-app --target aarch64-apple-ios-sim -- -D warnings
fi
echo "==> cargo test"
cargo test --workspace
echo "==> render tests with the web demo's highlighting engine"
# The apps highlight with Oniguruma; the web build can't. The golden
# fingerprint test fails if the two engines' HTML ever differs.
CARGO_TARGET_DIR=target/fancy RUSTFLAGS="--cfg kata_fancy_regex" cargo test -p kata-render
echo "==> frontend (types, lint, tests)"
pnpm -C app install --frozen-lockfile --silent
pnpm -C app check
pnpm -C app lint
pnpm -C app test
pnpm -C app e2e
echo "==> cargo deny (vulnerabilities, licences, sources)"
cargo deny check
echo "==> no long dashes"
scripts/no-dashes.sh
echo "==> a licence line in every source file"
scripts/spdx.sh
echo "==> no raw invisible characters"
scripts/no-invisibles.sh
echo "==> every link in the docs resolves"
scripts/tests/check-docs.test.sh
scripts/check-docs.sh
echo "==> nothing private in anything the repo has stored"
scripts/tests/leak-check.test.sh
scripts/leak-check.sh
echo "==> every shipped licence fits AGPL, and the list is current"
scripts/tests/licences.test.sh
scripts/licences.sh
echo "==> the release checks catch what they should"
scripts/tests/release-checks.test.sh
scripts/tests/version.test.sh
scripts/tests/release.test.sh
echo "All checks passed."
