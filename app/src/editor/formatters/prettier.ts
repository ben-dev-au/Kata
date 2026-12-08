// SPDX-License-Identifier: AGPL-3.0-or-later
// Prettier, for JavaScript, TypeScript, JSON and CSS: loaded on first use.

import type { Plugin } from "prettier";
import babel from "prettier/plugins/babel";
import estree from "prettier/plugins/estree";
import postcss from "prettier/plugins/postcss";
import * as prettier from "prettier/standalone";
import { type FormatOptions, type Run, Unreadable } from "./types";

function runner(parser: string, plugins: Plugin[]): Run {
  return async (code: string, options: FormatOptions) => {
    try {
      return await prettier.format(code, { parser, plugins, printWidth: options.width, quoteProps: "preserve", tabWidth: options.indent, useTabs: options.tabs });
    } catch (error) {
      const line = (error as { loc?: { start?: { line?: number } } }).loc?.start?.line ?? null;
      throw new Unreadable(line, String(error));
    }
  };
}

export const javascript = runner("babel", [babel, estree]);
export const typescript = runner("babel-ts", [babel, estree]);
export const json = runner("json", [babel, estree]);
export const css = runner("css", [postcss]);
