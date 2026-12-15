// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo: the app itself, plus a service worker (written by
// scripts/build-demo.sh) so it opens offline after the first visit.
import "../src/main";

if (import.meta.env.PROD && "serviceWorker" in navigator) {
  void navigator.serviceWorker.register("./sw.js");
}
