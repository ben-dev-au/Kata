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
/** How far the Zoom button goes in, unless a sliver of a picture needs more to be read. */
const STEP = 2;
/** How far a press of a key goes in, and how much of the frame it moves. */
const KEY_STEP = 1.5;
const KEY_MOVE = 0.2;

/** How many times its own size the frame may grow, across and down, as its picture is enlarged. */
export interface Room {
  readonly x: number;
  readonly y: number;
}

export const NO_ROOM: Room = { x: 1, y: 1 };

export interface Spot {
  readonly x: number;
  readonly y: number;
}

/** The frame's size at `z`, in the picture's whole size. */
export function frameAt(z: number, room: Room): Spot {
  return { x: Math.min(z, room.x), y: Math.min(z, room.y) };
}

/** `view` with no gap inside the frame's edges. */
export function within({ z, x, y }: View, room: Room): View {
  const frame = frameAt(z, room);
  // Adding nought turns a minus nought plain.
  const held = (v: number, size: number) => Math.min(0, Math.max(size - z, v)) + 0;
  return { z, x: held(x, frame.x), y: held(y, frame.y) };
}

/** `view` enlarged `by` times as the fingers' middle goes from one point of the frame to another. */
export function pinched(view: View, by: number, from: Spot, to: Spot, room = NO_ROOM): View {
  const z = Math.min(MOST, Math.max(1, view.z * by));
  const grown = z / view.z;
  return within({ z, x: to.x - (from.x - view.x) * grown, y: to.y - (from.y - view.y) * grown }, room);
}

/** `view` enlarged `by` times about a point of the frame, which stays put. */
export function zoomed(view: View, by: number, atX: number, atY: number, room = NO_ROOM): View {
  const at = { x: atX, y: atY };
  return pinched(view, by, at, at, room);
}

/** `view` moved by parts of the frame. */
export function moved(view: View, x: number, y: number, room = NO_ROOM): View {
  return within({ z: view.z, x: view.x + x, y: view.y + y }, room);
}

/** A point of the picture in the middle of the frame, as far as its edges allow. */
function centred(z: number, partX: number, partY: number, room: Room): View {
  const frame = frameAt(z, room);
  return within({ z, x: frame.x / 2 - partX * z, y: frame.y / 2 - partY * z }, room);
}

/** Zoomed in on a point of the picture. */
export function onPart(partX: number, partY: number, room = NO_ROOM): View {
  return centred(Math.min(MOST, Math.max(STEP, room.x, room.y)), partX, partY, room);
}

/** `view` moved to a part of the picture, unless all of it is in sight. */
export function bring(view: View, part: { left: number; top: number; width: number; height: number }, room = NO_ROOM): View {
  const frame = frameAt(view.z, room);
  const seen = (at: number, size: number, from: number, most: number) => at * view.z + from >= 0 && (at + size) * view.z + from <= most;
  if (seen(part.left, part.width, view.x, frame.x) && seen(part.top, part.height, view.y, frame.y)) {
    return view;
  }
  return centred(view.z, part.left + part.width / 2, part.top + part.height / 2, room);
}

const LOOKS: Record<string, readonly [number, number]> = { ArrowLeft: [1, 0], ArrowRight: [-1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] };

/** Where a key takes `view`; `null` for one that does nothing here. */
export function keyed(view: View, key: string, room = NO_ROOM): View | null {
  const frame = frameAt(view.z, room);
  if (key === "+" || key === "=" || key === "-") {
    return zoomed(view, key === "-" ? 1 / KEY_STEP : KEY_STEP, frame.x / 2, frame.y / 2, room);
  }
  const look = LOOKS[key];
  return look && view.z > 1 ? moved(view, look[0] * KEY_MOVE * frame.x, look[1] * KEY_MOVE * frame.y, room) : null;
}
