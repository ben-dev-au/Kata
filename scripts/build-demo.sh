#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Builds the web demo into app/dist-demo/: static files to serve from any
# folder. Kata's core is built for the browser (crates/kata-web), the page
# in demo mode, and a service worker caches every file under a name holding
# the build's hash, so a new build replaces the old copy. Fails if any
# built file holds a home folder's path.
set -euo pipefail
root="$(git rev-parse --show-toplevel)"
cd "$root"

llvm="${LLVM_PREFIX:-/opt/homebrew/opt/llvm}"
[ -x "$llvm/bin/clang" ] || { echo "build-demo: needs LLVM's clang at $llvm/bin (brew install llvm, or set LLVM_PREFIX)." >&2; exit 2; }
export CC_wasm32_unknown_unknown="$llvm/bin/clang"
export AR_wasm32_unknown_unknown="$llvm/bin/llvm-ar"
# No path from this machine in the build (the last match wins in rustc),
# passed unit-separated, since a path may hold a space.
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=home$sep--remap-path-prefix=$cargo_home=cargo$sep--remap-path-prefix=$root=kata"
unset RUSTFLAGS
export CARGO_TARGET_DIR="$root/target/demo-build"

echo "==> Kata's core for the browser"
cargo build -p kata-web --target wasm32-unknown-unknown --profile app
rm -rf app/demo/pkg
wasm-bindgen --target web --no-typescript --out-dir app/demo/pkg --out-name kata_web \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/app/kata_web.wasm"

echo "==> the page"
pnpm -C app exec vite build --mode demo

echo "==> the service worker"
python3 -I - app/dist-demo <<'PY'
import hashlib, json, os, sys
out = sys.argv[1]
files = sorted(os.path.relpath(os.path.join(d, f), out) for d, _, fs in os.walk(out) for f in fs if f != "sw.js")
digest = hashlib.sha256()
for name in files:
    digest.update(name.encode() + b"\0" + open(os.path.join(out, name), "rb").read())
cache = "kata-demo-" + digest.hexdigest()[:16]
listed = json.dumps(["./"] + ["./" + f for f in files])
sw = f"""// SPDX-License-Identifier: AGPL-3.0-or-later
// Written by scripts/build-demo.sh: every file of this build, cached under a
// name holding its hash, so a new build replaces the old copy.
const CACHE = "{cache}";
const FILES = {listed};
self.addEventListener("install", (event) => {{
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES)).then(() => self.skipWaiting()));
}});
self.addEventListener("activate", (event) => {{
  event.waitUntil(
    caches.keys().then((names) => Promise.all(names.filter((n) => n.startsWith("kata-demo-") && n !== CACHE).map((n) => caches.delete(n)))).then(() => self.clients.claim()),
  );
}});
self.addEventListener("fetch", (event) => {{
  const url = new URL(event.request.url);
  if (event.request.method !== "GET" || url.origin !== self.location.origin) return;
  event.respondWith(caches.match(event.request, {{ ignoreSearch: true }}).then((hit) => hit ?? fetch(event.request)));
}});
"""
open(os.path.join(out, "sw.js"), "w").write(sw)
print(f"{len(files)} files cached as {cache}")
PY

echo "==> no home folder in any file"
if grep -rlaE '(/Users|/home)/[A-Za-z0-9._-]+/' app/dist-demo; then
  echo "build-demo: the files above hold a home folder's path" >&2
  exit 1
fi
echo "The demo is in app/dist-demo."
