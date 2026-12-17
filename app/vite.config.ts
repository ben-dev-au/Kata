// SPDX-License-Identifier: AGPL-3.0-or-later
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";

// The release app's content policy, so the end-to-end tests run under the
// same rules as Kata's window.
const tauri = JSON.parse(readFileSync(new URL("../crates/kata-app/tauri.conf.json", import.meta.url), "utf8")) as {
  version: string;
  app: { security: { csp: string } };
};

// Tauri serves the dev build on a fixed port and reads `dist` for release.
export default defineConfig({
  plugins: [svelte()],
  // The app's version, as the release is built with it, for About.
  define: { __KATA_VERSION__: JSON.stringify(tauri.version) },
  clearScreen: false,
  // Fonts and other files served as they are.
  publicDir: "static",
  server: { port: 1420, strictPort: true },
  preview: { headers: { "Content-Security-Policy": tauri.app.security.csp } },
  build: { target: "es2022", outDir: "dist", emptyOutDir: true },
  resolve: process.env["VITEST"] ? { conditions: ["browser"] } : {},
  test: {
    environment: "jsdom",
    include: ["src/**/*.test.ts"],
    setupFiles: ["src/test-setup.ts"],
  },
});
