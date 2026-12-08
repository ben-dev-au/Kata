// SPDX-License-Identifier: AGPL-3.0-or-later
// clang-format downloads when needed: its package's main and web entries
// name the WebAssembly file, which would put 2.6 MB into the app.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";

function sources(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    // Tests never ship, and one reads the file itself.
    const shipped = /\.(ts|svelte)$/.test(entry.name) && !entry.name.endsWith(".test.ts");
    return entry.isDirectory() ? sources(path) : shipped ? [path] : [];
  });
}

test("clang_format_is_loaded_only_through_its_inner_modules", () => {
  const imports = sources("src").flatMap((path) =>
    [...readFileSync(path, "utf8").matchAll(/["'](@wasm-fmt\/clang-format[^"']*)["']/g)].map((m) => m[1]),
  );
  expect(new Set(imports)).toEqual(new Set(["@wasm-fmt/clang-format/clang-format-binding.js", "@wasm-fmt/clang-format/clang-format.js"]));
});
