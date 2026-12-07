// SPDX-License-Identifier: AGPL-3.0-or-later
// Drag to grade: how far a card has moved decides its tint, and past the
// line, its grade. Pure, so the feel is tested without a pointer.

/** Past this many pixels, letting go grades. */
export const FAR = 70;
/** Below this, a drag shows no side yet: a hand is never perfectly still. */
export const DEAD = 6;
/** The most a card sways with the hand's speed, degrees. */
export const MAX_SWAY = 6;
/** Degrees of lean per pixel moved. */
const LEAN = 0.04;
/** Degrees of sway per pixel a move. */
const SWAY = 0.8;
/** How much of each new move the smoothed speed takes. */
const SMOOTH = 0.3;

export interface Feel {
  /** Towards Good (1), Again (-1), or neither. */
  side: -1 | 0 | 1;
  /** The tint's strength: up to a half while dragging, full past the line. */
  strength: number;
  /** Past the line: letting go grades. */
  far: boolean;
}

const NONE: Feel = { side: 0, strength: 0, far: false };

/** What a card `dx` pixels from home shows. Before the answer shows, nothing. */
export function feel(dx: number, revealed: boolean): Feel {
  const distance = Math.abs(dx);
  if (!revealed || distance < DEAD) {
    return NONE;
  }
  const far = distance > FAR;
  return { side: dx > 0 ? 1 : -1, strength: far ? 1 : Math.min(1, distance / FAR) / 2, far };
}

/** The grade a card let go of `dx` pixels from home gives, if any. */
export function release(dx: number, revealed: boolean): "good" | "again" | null {
  if (!revealed || Math.abs(dx) <= FAR) {
    return null;
  }
  return dx > 0 ? "good" : "again";
}

/** The hand's smoothed speed, pixels a move, after a move of `step`. */
export function speed(previous: number, step: number): number {
  return previous * (1 - SMOOTH) + step * SMOOTH;
}

/** The card's turn, degrees: a lean with distance, and a sway with speed. */
export function tilt(dx: number, velocity: number): number {
  return dx * LEAN + Math.max(-MAX_SWAY, Math.min(MAX_SWAY, velocity * SWAY));
}
