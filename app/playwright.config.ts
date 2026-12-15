// SPDX-License-Identifier: AGPL-3.0-or-later
// Screens are tested on the built frontend over `FakeCore`, at a phone size
// and a desktop size, in both engines Kata's webviews use.
import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "tests",
  // The demo runs on its own build: playwright.demo.config.ts.
  testIgnore: "demo.spec.ts",
  fullyParallel: false,
  workers: 1,
  reporter: "line",
  use: { baseURL: "http://localhost:4173" },
  // Chromium as on Windows and Android, WebKit as on the Mac and iPhone.
  projects: [
    { name: "phone", use: { ...devices["Desktop Chrome"], viewport: { width: 390, height: 844 } } },
    { name: "desktop", use: { ...devices["Desktop Chrome"], viewport: { width: 1280, height: 800 } } },
    { name: "phone-webkit", use: { ...devices["Desktop Safari"], viewport: { width: 390, height: 844 } } },
    { name: "desktop-webkit", use: { ...devices["Desktop Safari"], viewport: { width: 1280, height: 800 } } },
  ],
  webServer: { command: "pnpm build && pnpm exec vite preview --port 4173 --strictPort", port: 4173, reuseExistingServer: false },
});
