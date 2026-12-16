// SPDX-License-Identifier: AGPL-3.0-or-later
import js from "@eslint/js";
import svelte from "eslint-plugin-svelte";
import globals from "globals";
import ts from "typescript-eslint";

export default ts.config(
  // Build output, ignored by git too: the demo's page and the core it runs, built for the web.
  { ignores: ["dist/", "dist-demo/", "demo/pkg/", "node_modules/", "test-results/", "playwright-report/"] },
  js.configs.recommended,
  ...ts.configs.strict,
  ...svelte.configs.recommended,
  // __KATA_VERSION__ is the app version, set at build time (vite.config.ts).
  { languageOptions: { globals: { ...globals.browser, __KATA_VERSION__: "readonly" } } },
  {
    files: ["**/*.svelte", "**/*.svelte.ts"],
    languageOptions: { parserOptions: { parser: ts.parser } },
  },
);
