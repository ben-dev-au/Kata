// SPDX-License-Identifier: AGPL-3.0-or-later
// How far into a picture is shown. Pure, so the feel is tested without a
// pointer: everything is a part of the frame the picture sits in.

export interface View {
  /** How many times its whole size. */
  readonly z: number;
  /** Where the picture's top left corner is, right and down from the frame's. */
  readonly x: number;
  readonly y: number;
}

export const WHOLE: View = { z: 1, x: 0, y: 0 };
/** The most a picture is enlarged. */
export const MOST = 8;
/** How far the Zoom button goes in. */
const STEP = 2;

/** `view` with no gap inside the frame's edges. */
function within({ z, x, y }: View): View {
  // Adding nought turns a minus nought plain.
  const held = (v: number) => Math.min(0, Math.max(1 - z, v)) + 0;
  return { z, x: held(x), y: held(y) };
}

/** `view` enlarged `by` times about a point of the frame, which stays put. */
export function zoomed(view: View, by: number, atX: number, atY: number): View {
  const z = Math.min(MOST, Math.max(1, view.z * by));
  const grown = z / view.z;
  return within({ z, x: atX - (atX - view.x) * grown, y: atY - (atY - view.y) * grown });
}

/** `view` moved by parts of the frame. */
export function moved(view: View, x: number, y: number): View {
  return within({ z: view.z, x: view.x + x, y: view.y + y });
}

/** Zoomed in on a point of the picture. */
export function onPart(partX: number, partY: number): View {
  return within({ z: STEP, x: 0.5 - partX * STEP, y: 0.5 - partY * STEP });
}
