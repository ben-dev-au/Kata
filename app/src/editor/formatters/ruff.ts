// SPDX-License-Identifier: AGPL-3.0-or-later
// Python, by Ruff's formatter compiled to WebAssembly: loaded on first use.

import init, { format } from "@wasm-fmt/ruff_fmt/web";
import wasm from "@wasm-fmt/ruff_fmt/wasm?url";
import { lineIn, type Run, Unavailable, Unreadable } from "./types";

let ready: Promise<unknown> | null = null;

/** The line holding byte `offset` (Ruff names a byte range). */
function lineAtByte(code: string, offset: number): number {
  const before = new TextEncoder().encode(code).slice(0, offset);
  return new TextDecoder().decode(before).split("\n").length;
}

export const python: Run = async (code, options) => {
  ready ??= init(wasm).catch((error: unknown) => {
    ready = null;
    throw error;
  });
  try {
    await ready;
  } catch {
    throw new Unavailable("The Python formatter couldn't start.");
  }
  try {
    return format(code, "card.py", { indent_style: options.tabs ? "tab" : "space", indent_width: options.indent, line_width: options.width });
  } catch (error) {
    const message = String(error);
    const range = /byte range (\d+)\.\./.exec(message);
    throw new Unreadable(range?.[1] ? lineAtByte(code, Number(range[1])) : lineIn(message), message);
  }
};
