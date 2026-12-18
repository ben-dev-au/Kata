// SPDX-License-Identifier: AGPL-3.0-or-later
// Kata's core built for the browser (crates/kata-web, by wasm-bindgen).
// The demo build resolves it to that build; every other build to
// kata-web-absent.ts, so the apps never carry it.
declare module "kata-web" {
  /** Loads the WebAssembly. */
  export default function load(): Promise<unknown>;
  /** Opens the library: kept in the browser's private storage (`kept`), or in memory where there is none. The sample decks go in the first time. */
  export function open(): Promise<{ kept: boolean }>;
  /** Removes the library, so the next `open` starts again from the sample decks. */
  export function reset(): Promise<void>;
  /** One command, by the name the apps use, with the same arguments; throws the same error JSON. */
  export function call(command: string, args: unknown): Promise<unknown>;
}
