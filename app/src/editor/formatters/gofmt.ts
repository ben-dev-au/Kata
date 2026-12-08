// SPDX-License-Identifier: AGPL-3.0-or-later
// Go, by gofmt compiled to WebAssembly: loaded on first use. gofmt has no
// settings: tabs, and no line width.

import init, { format } from "@wasm-fmt/gofmt/web";
import wasm from "@wasm-fmt/gofmt/wasm?url";
import { lineIn, type Run, Unavailable, Unreadable } from "./types";

let ready: Promise<unknown> | null = null;

export const go: Run = async (code) => {
  ready ??= init(wasm).catch((error: unknown) => {
    ready = null;
    throw error;
  });
  try {
    await ready;
  } catch {
    throw new Unavailable("The Go formatter couldn't start.");
  }
  try {
    return format(code);
  } catch (error) {
    const message = String(error);
    throw new Unreadable(lineIn(message), message);
  }
};
