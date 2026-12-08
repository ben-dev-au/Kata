// SPDX-License-Identifier: AGPL-3.0-or-later
// C, C++ and Java, by clang-format compiled to WebAssembly. Its 2.6 MB isn't
// in the app: it downloads the first time it's needed (download.ts).

import { format, set_wasm } from "@wasm-fmt/clang-format/clang-format-binding.js";
import { createModule } from "@wasm-fmt/clang-format/clang-format.js";
import { type FormatOptions, type Run, Unavailable, Unreadable } from "./types";

let ready: Promise<void> | null = null;

async function start(bytes: Uint8Array): Promise<void> {
  const module = await WebAssembly.compile(new Uint8Array(bytes));
  set_wasm(createModule({ wasm: module }));
}

function style(options: FormatOptions): string {
  const tabs = options.tabs ? "ForIndentation" : "Never";
  return `{BasedOnStyle: Google, ColumnLimit: ${String(options.width)}, IndentWidth: ${String(options.indent)}, TabWidth: ${String(options.indent)}, UseTab: ${tabs}}`;
}

/**
 * A runner for `file` (its extension picks the language). `bytes` gives the
 * formatter, or throws `Unavailable` saying why it can't.
 */
export function clang(file: "main.cpp" | "main.java", bytes: () => Promise<Uint8Array>): Run {
  return async (code, options) => {
    if (!ready) {
      const wasm = await bytes();
      ready = start(wasm).catch((error: unknown) => {
        ready = null;
        throw error;
      });
    }
    try {
      await ready;
    } catch {
      throw new Unavailable("The C, C++ and Java formatter couldn't start.");
    }
    try {
      return format(code, file, style(options));
    } catch (error) {
      throw new Unreadable(null, String(error));
    }
  };
}
