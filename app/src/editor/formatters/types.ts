// SPDX-License-Identifier: AGPL-3.0-or-later
// What every formatter takes and how it says it couldn't read the code.

export type Width = 60 | 80 | 100;

/** Fits a phone card without scrolling sideways (decisions, section 7). */
export const DEFAULT_WIDTH: Width = 60;

export interface FormatOptions {
  width: Width;
  /** Spaces per level, or one tab when `tabs`. */
  indent: number;
  tabs: boolean;
}

/** One formatter: the code in, the code formatted out. Throws `Unreadable` for code it can't read. */
export type Run = (code: string, options: FormatOptions) => Promise<string>;

/** The code couldn't be read, at `line` if the formatter said where. */
export class Unreadable extends Error {
  constructor(
    readonly line: number | null,
    message: string,
  ) {
    super(message);
    this.name = "Unreadable";
  }
}

/** The formatter itself couldn't start (its WebAssembly didn't load). */
export class Unavailable extends Error {
  constructor(message: string) {
    super(message);
    this.name = "Unavailable";
  }
}

/** The first line number a message gives as "line N" or "N:M", if any. */
export function lineIn(message: string): number | null {
  const found = /\bline (\d+)/i.exec(message) ?? /^(?:\S*?:)?(\d+):\d+/m.exec(message);
  return found?.[1] ? Number(found[1]) : null;
}
