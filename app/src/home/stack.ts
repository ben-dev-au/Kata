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
  /** How far its turn raises one side, and lowers the other, px. */
  readonly lift: number;
}

export interface Stack {
  /** Back to front. */
  readonly sheets: readonly Sheet[];
  /** How far the stack reaches below the top sheet, px. */
  readonly pad: number;
  /** The top sheet's own lift, px. */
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
const MAX_LIFT = 9;
const MAX_TILT = 3.5;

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
    const lift = spread(MAX_LIFT);
    sheets.push({ x, y: (pad * i) / count, lift });
  }
  return { sheets, pad, tilt: spread(MAX_TILT) };
}

/** The turn that lifts a side by `lift`, as CSS. By the lift and not an angle,
    since one angle swings a wide pile's corners into its neighbours. Read
    against the nearest size container, the pile; a narrow one turns no
    further than one 18rem wide. */
export function turned(lift: number): string {
  return `rotate(atan2(${lift.toFixed(1)}px, max(50cqw, 9rem)))`;
}

/** The margin that holds a whole pile, turned corners and all, with the page's step under it. */
export function roomFor({ sheets, tilt }: Stack): string {
  const lifts = [{ y: 0, lift: tilt }, ...sheets];
  const above = Math.max(...lifts.map(({ y, lift }) => Math.abs(lift) - y), 0);
  const below = Math.max(...lifts.map(({ y, lift }) => Math.abs(lift) + y));
  return `${above.toFixed(1)}px 0 calc(${below.toFixed(1)}px + var(--space-head))`;
}
