// SPDX-License-Identifier: AGPL-3.0-or-later
// A full page that grows out of the button pressed and shrinks back into
// it (FLIP: the layer is laid out full size, then drawn first at the
// button's place and scaled to its own). Transforms and opacity only.
import { DURATION, SPRING_EASING } from "./spring";

interface Box {
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

/** The transform that draws `to` (with its origin at the top left) over `from`. */
export function boxTransform(from: Box, to: Box): string {
  const sx = from.width / Math.max(to.width, 1);
  const sy = from.height / Math.max(to.height, 1);
  return `translate(${from.left - to.left}px, ${from.top - to.top}px) scale(${sx}, ${sy})`;
}

/** Grow `layer` out of `from`; its `content` fades in once it is mostly open. */
export function growFrom(layer: HTMLElement, content: HTMLElement, from: Box): Animation[] {
  const start = boxTransform(from, layer.getBoundingClientRect());
  return [
    layer.animate([{ transform: start }, { transform: "none" }], { duration: DURATION, easing: SPRING_EASING }),
    content.animate([{ opacity: 0 }, { opacity: 0, offset: 0.45 }, { opacity: 1 }], { duration: DURATION }),
  ];
}

/** Shrink `layer` into `to`, or fade it when the button is gone; resolves once it is out of sight. */
export function shrinkInto(layer: HTMLElement, content: HTMLElement, to: Box | null): Promise<void> {
  const fill: KeyframeAnimationOptions = { duration: DURATION, easing: SPRING_EASING, fill: "forwards" };
  const moves = to
    ? layer.animate([{ transform: "none" }, { transform: boxTransform(to, layer.getBoundingClientRect()) }], fill)
    : layer.animate([{ opacity: 1 }, { opacity: 0 }], fill);
  content.animate([{ opacity: 1 }, { opacity: 0 }], { duration: Math.round(DURATION / 2), fill: "forwards" });
  return new Promise((resolve) => {
    moves.addEventListener("finish", () => resolve(), { once: true });
    moves.addEventListener("cancel", () => resolve(), { once: true });
  });
}
