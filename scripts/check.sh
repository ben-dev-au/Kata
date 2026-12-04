#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# The single "is everything green" command. Stops at the first failure.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

echo "==> cargo fmt"
cargo fmt --all --check
echo "==> cargo clippy"
cargo clippy --workspace --all-targets -- -D warnings
echo "==> cargo test"
cargo test --workspace
echo "==> cargo deny (vulnerabilities, licences, sources)"
cargo deny check
echo "==> no long dashes"
scripts/no-dashes.sh
echo "All checks passed."
