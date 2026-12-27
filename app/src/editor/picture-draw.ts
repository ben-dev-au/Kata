// SPDX-License-Identifier: AGPL-3.0-or-later
// Where a box goes as it is drawn, moved and sized. Pure, and all in parts
// of the picture's own width and height.
import type { PictureBox } from "../card/picture";
import { frameAt, NO_ROOM, type View } from "../card/zoom";
import type { Area } from "./picture-edit.svelte";

export interface Point {
  readonly x: number;
  readonly y: number;
}

/** The smallest a box is made: big enough to press. */
export const LEAST = 0.015;

const clamp = (n: number, least: number, most: number) => Math.min(Math.max(n, least), Math.max(least, most));

/** The box with these two points as opposite corners, kept on the picture. */
export function between(a: Point, b: Point): Area {
  const [ax, ay, bx, by] = [a.x, a.y, b.x, b.y].map((n) => clamp(n, 0, 1)) as [number, number, number, number];
  return { left: Math.min(ax, bx), top: Math.min(ay, by), width: Math.abs(ax - bx), height: Math.abs(ay - by) };
}

/** `box` moved, stopping at the picture's edges; one over an edge already goes no further. */
export function movedBy({ left, top, width, height }: Area, x: number, y: number): Area {
  const along = (at: number, size: number, by: number) => clamp(at + by, Math.min(0, at), Math.max(1 - size, at));
  return { left: along(left, width, x), top: along(top, height, y), width, height };
}

/** `box` with its far corner moved, on a picture `shape` times as wide as high. A turned box is sized along its own sides. */
export function sizedBy({ left, top, width, height, turn }: Area & Pick<PictureBox, "turn">, x: number, y: number, shape: number): Area {
  const angle = (turn * Math.PI) / 180;
  const [cos, sin] = [Math.cos(angle), Math.sin(angle)];
  const across = x * cos + (y * sin) / shape;
  const down = -x * sin * shape + y * cos;
  // A turned box has no edge of the picture to stop at.
  const [widest, highest] = turn === 0 ? [1 - left, 1 - top] : [1, 1];
  return { left, top, width: clamp(width + across, LEAST, widest), height: clamp(height + down, LEAST, highest) };
}

/** A new box in the middle of the part of the picture seen, for one put there without a pointer. */
export function middleOf({ z, x, y }: View, room = NO_ROOM): Area {
  const [width, height] = [0.2 / z, 0.1 / z];
  const frame = frameAt(z, room);
  return { left: (frame.x / 2 - x) / z - width / 2, top: (frame.y / 2 - y) / z - height / 2, width, height };
}
