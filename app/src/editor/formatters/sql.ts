// SPDX-License-Identifier: AGPL-3.0-or-later
// SQL Formatter: loaded on first use.

import { format } from "sql-formatter";
import { type FormatOptions, lineIn, Unreadable } from "./types";

export function sql(code: string, options: FormatOptions): Promise<string> {
  try {
    return Promise.resolve(
      format(code, {
        language: "sql",
        tabWidth: options.indent,
        useTabs: options.tabs,
        keywordCase: "upper",
        // How wide a bracketed expression may be and stay on one line.
        expressionWidth: Math.max(30, options.width - 20),
      }),
    );
  } catch (error) {
    return Promise.reject(new Unreadable(lineIn(String(error)), String(error)));
  }
}
