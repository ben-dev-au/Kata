// SPDX-License-Identifier: AGPL-3.0-or-later
// The web demo's tests, on the demo as it ships: scripts/build-demo.sh's
// static files, served from their own folder.
import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "tests",
  testMatch: "demo.spec.ts",
  fullyParallel: false,
  workers: 1,
  reporter: "line",
  use: { baseURL: "http://localhost:4174/" },
  projects: [
    { name: "phone", use: { ...devices["Desktop Chrome"], viewport: { width: 390, height: 844 } } },
    { name: "desktop-webkit", use: { ...devices["Desktop Safari"], viewport: { width: 1280, height: 800 } } },
  ],
  webServer: {
    command: "bash ../scripts/build-demo.sh && pnpm exec vite preview --outDir dist-demo --port 4174 --strictPort",
    port: 4174,
    reuseExistingServer: false,
  },
});
