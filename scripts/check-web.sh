#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds the core, renderer, commands and the web demo's core for the
# browser (wasm32-unknown-unknown). SQLite's C code needs a clang that can
# target wasm, so this uses Homebrew's LLVM.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

llvm="${LLVM_PREFIX:-/opt/homebrew/opt/llvm}"
if [ ! -x "$llvm/bin/clang" ]; then
  echo "check-web: needs LLVM's clang at $llvm/bin (brew install llvm, or set LLVM_PREFIX)." >&2
  exit 2
fi
export CC_wasm32_unknown_unknown="$llvm/bin/clang"
export AR_wasm32_unknown_unknown="$llvm/bin/llvm-ar"

cargo build -p kata-core -p kata-render -p kata-sync -p kata-commands -p kata-web --target wasm32-unknown-unknown --release
echo "Web build passed."
