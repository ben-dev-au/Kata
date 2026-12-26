// SPDX-License-Identifier: AGPL-3.0-or-later
// How many of a row's tags fit in its cell, worked out from their letters:
// measuring every row as it is drawn would hold up a long table.

/** The Tags cell's room, in rem, and what a tag and "+12" take of it. */
const ROOM = 8.75;
const AROUND = 1.25;
const LETTER = 0.45;
const MORE = 1.75;

/** Letters as wide as two: Chinese, Japanese, Korean and emoji. */
const WIDE = /[\u1100-\u115F\u2E80-\uA4CF\uAC00-\uD7A3\uF900-\uFAFF\uFE30-\uFE6F\uFF00-\uFF60]|\p{Extended_Pictographic}/u;

function width(tag: string): number {
  return AROUND + [...tag].reduce((sum, letter) => sum + (WIDE.test(letter) ? 2 * LETTER : LETTER), 0);
}

/** How many of `names` to show when the row has `count` tags in all: at least one, which may be cut short. */
export function fitting(names: readonly string[], count: number): number {
  let used = 0;
  let fits = 0;
  for (const name of names) {
    used += width(name);
    const more = fits + 1 < count ? MORE : 0;
    if (used + more > ROOM) break;
    fits += 1;
  }
  return Math.min(names.length, Math.max(1, fits));
}
