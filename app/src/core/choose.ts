// SPDX-License-Identifier: AGPL-3.0-or-later
// Pick the core: the app's commands inside Kata, or made-up data in a plain
// browser (tests, screenshots, design work). Each is loaded only when used.
import type { CoreApi, OpenFailure } from "./api";

const FAILURES = new Set<string>(["newer", "locked", "damaged", "disk", "unknown"]);

function isFailure(value: string | null): value is OpenFailure {
  return value !== null && FAILURES.has(value);
}

export async function chooseCore(where: Window = window): Promise<CoreApi> {
  if (import.meta.env.MODE === "demo") {
    const { startWasmCore } = await import("./wasm");
    return startWasmCore();
  }
  // A release's page (`vite build --mode app`, from tauri.conf.json) only
  // ever runs in Kata, so the made-up core below is left out of it.
  if (import.meta.env.MODE === "app" || "__TAURI_INTERNALS__" in where) {
    const { TauriCore } = await import("./tauri");
    return new TauriCore();
  }
  const { FakeCore, PRESETS, SCREENSHOT } = await import("./fake");
  const params = new URLSearchParams(where.location.search);
  const failure = params.get("fail");
  const preset = params.get("library") ?? "";
  const size = Object.hasOwn(PRESETS, preset) ? (PRESETS[preset] ?? SCREENSHOT) : SCREENSHOT;
  const { DEMO_CAPABILITIES } = await import("./api");
  // `?build=demo`: the web demo's screens, over made-up data.
  const capabilities = params.get("build") === "demo" ? DEMO_CAPABILITIES : undefined;
  const fake = new FakeCore({ ...size, ...(isFailure(failure) ? { failure } : {}), ...(capabilities ? { capabilities } : {}) });
  // Only made-up data is reachable this way: tests change it as another window would.
  Object.defineProperty(where, "kataFake", { value: fake });
  return fake;
}
