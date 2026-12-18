// SPDX-License-Identifier: AGPL-3.0-or-later
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

// The release app's content policy, so the end-to-end tests run under the
// same rules as Kata's window.
const tauri = JSON.parse(readFileSync(new URL("../crates/kata-app/tauri.conf.json", import.meta.url), "utf8")) as {
  version: string;
  app: { security: { csp: string } };
};

// The web demo (`vite build --mode demo`, by scripts/build-demo.sh): its
// own page in demo/, Kata's core for the browser from crates/kata-web, and
// relative addresses, so it can be served from any folder.
const demo = (mode: string) => mode === "demo";
const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));

// Tauri serves the dev build on a fixed port and reads `dist` for release.
export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  ...(demo(mode) ? { root: here("demo"), base: "./" } : {}),
  // The app's version, as the release is built with it, for About.
  define: { __KATA_VERSION__: JSON.stringify(tauri.version) },
  clearScreen: false,
  // Fonts and other files served as they are.
  publicDir: here("static"),
  server: { port: 1420, strictPort: true },
  preview: { headers: { "Content-Security-Policy": tauri.app.security.csp } },
  build: { target: "es2022", outDir: here(demo(mode) ? "dist-demo" : "dist"), emptyOutDir: true },
  worker: { format: "es" as const },
  resolve: {
    ...(process.env["VITEST"] ? { conditions: ["browser"] } : {}),
    alias: { "kata-web": demo(mode) ? here("demo/pkg/kata_web.js") : here("src/core/kata-web-absent.ts") },
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.ts"],
    setupFiles: ["src/test-setup.ts"],
  },
}));
