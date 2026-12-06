// SPDX-License-Identifier: AGPL-3.0-or-later
// A deck drawn as a loose stack of sheets: more sheets, and a thicker
// stack, as more is due; looser as less of the deck is mastered. Seeded by
// the deck's id, so a stack never jumps between launches.
import { hash, seeded } from "./seeded";

export interface Sheet {
  /** Sideways offset, px. */
  readonly x: number;
  /** Downward offset, px. */
  readonly y: number;
  /** Turn, degrees. */
  readonly turn: number;
}

export interface Stack {
  /** Back to front. */
  readonly sheets: readonly Sheet[];
  /** How far the stack reaches below the top sheet, px. */
  readonly pad: number;
  /** The top sheet's own turn, degrees. */
  readonly tilt: number;
}

export interface StackCounts {
  readonly due: number;
  readonly mastered: number;
  readonly total: number;
}

const MAX_SHEETS = 4;
const CARDS_PER_SHEET = 4;
const MAX_PAD = 18;
const MAX_SHIFT = 8;
const MAX_TURN = 3.6;
const MAX_TILT = 1.4;

const FLAT: Stack = { sheets: [], pad: 0, tilt: 0 };

export function stackOf(id: string, { due, mastered, total }: StackCounts): Stack {
  if (due <= 0) {
    return FLAT;
  }
  const unmastered = total > 0 ? 1 - Math.min(1, mastered / total) : 0;
  const loose = unmastered ** 0.6;
  const random = seeded(hash(id));
  const spread = (most: number) => (random() - 0.5) * 2 * most * loose;
  const pad = Math.min(MAX_PAD, 3 + 5.5 * Math.log2(1 + due / 3));
  const count = Math.min(MAX_SHEETS, Math.ceil(due / CARDS_PER_SHEET));
  const sheets: Sheet[] = [];
  for (let i = count; i >= 1; i -= 1) {
    const x = spread(MAX_SHIFT);
    const turn = spread(MAX_TURN);
    sheets.push({ x, y: (pad * i) / count, turn });
  }
  return { sheets, pad, tilt: spread(MAX_TILT) };
}
