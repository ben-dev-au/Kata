// SPDX-License-Identifier: AGPL-3.0-or-later
// Types for the two inner modules of @wasm-fmt/clang-format that clang.ts
// uses. Its web entry names the WebAssembly file, which would put the file
// in the app's own; here the file comes from the download instead.

declare module "@wasm-fmt/clang-format/clang-format.js" {
  export function createModule(module: { wasm: WebAssembly.Module }): unknown;
}

declare module "@wasm-fmt/clang-format/clang-format-binding.js" {
  export function set_wasm(wasm: unknown): void;
  export function format(content: string, filename?: string, style?: string): string;
}
