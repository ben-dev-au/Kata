// SPDX-License-Identifier: AGPL-3.0-or-later
// Drawing on the picture with one finger or the mouse: a drag on the
// picture makes a box, on a box moves it, and on its corner sizes it. Two
// fingers are the zoom's, and undo what one had begun.
import { PINCH } from "../card/zoom-gestures";
import { between, LEAST, movedBy, sizedBy, type Point } from "./picture-draw";
import type { PictureDesk } from "./picture-desk.svelte";
import type { Area, EditBox, PictureEdit } from "./picture-edit.svelte";

/** How far a finger may shake, in pixels, before a press is a drag. */
const SHAKE = 4;

interface Hold {
  pointer: number;
  /** Where it was pressed: on the screen, and as parts of the picture. */
  screen: Point;
  at: Point;
  /** The box pressed, as it was; `null` on bare picture. */
  on: EditBox | null;
  sizing: boolean;
  /** The box being changed, once the press is a drag. */
  moves: number | null;
}

interface Drawing {
  edit: PictureEdit;
  desk: PictureDesk;
  /** Width over height of the picture. */
  shape: () => number;
  /** A box was pressed, or bare picture (`null`): whether to take hold of it. */
  onpress: (id: number | null) => boolean;
  /** A drag ended, having made or changed box `id`. */
  ondone: (id: number) => void;
}

export function boxGestures({ edit, desk, shape, onpress, ondone }: Drawing) {
  return (frame: HTMLElement) => {
    let hold: Hold | null = null;

    const part = (event: PointerEvent): Point => {
      const at = (frame.querySelector("[data-picture-sheet]") ?? frame).getBoundingClientRect();
      return { x: (event.clientX - at.left) / Math.max(1, at.width), y: (event.clientY - at.top) / Math.max(1, at.height) };
    };

    const press = (event: PointerEvent) => {
      if (event.button > 0 || !event.isPrimary || hold !== null) {
        return;
      }
      // Never the page's own swipe back.
      event.stopPropagation();
      const target = event.target as Element;
      const id = target.closest<HTMLElement>("[data-box]")?.dataset["box"];
      const on = edit.boxes.find((b) => String(b.id) === id) ?? null;
      if (!onpress(on?.id ?? null)) {
        return;
      }
      hold = { pointer: event.pointerId, screen: { x: event.clientX, y: event.clientY }, at: part(event), on, sizing: target.closest("[data-grip]") !== null, moves: null };
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", lift);
      window.addEventListener("pointercancel", cancel);
    };

    /** Where the box goes with the pointer at `now`. */
    const area = ({ on, sizing, at }: Hold, now: Point): Area => {
      if (on === null) return between(at, now);
      return sizing ? sizedBy(on.box, now.x - at.x, now.y - at.y, shape()) : movedBy(on.box, now.x - at.x, now.y - at.y);
    };

    const move = (event: PointerEvent) => {
      if (hold?.pointer !== event.pointerId) {
        return;
      }
      // Let go out of sight (the window lost focus).
      if (event.pointerType === "mouse" && event.buttons === 0) {
        lift(event);
        return;
      }
      const to = area(hold, part(event));
      if (hold.moves !== null) {
        edit.place(hold.moves, to);
      } else if (Math.hypot(event.clientX - hold.screen.x, event.clientY - hold.screen.y) >= SHAKE) {
        edit.begin();
        hold.moves = hold.on?.id ?? edit.add(desk.draws, to);
        edit.place(hold.moves, to);
      }
    };

    const lift = (event: PointerEvent) => {
      if (hold?.pointer !== event.pointerId) {
        return;
      }
      const { moves, on } = hold;
      const made = on === null ? edit.boxes.find((b) => b.id === moves)?.box : undefined;
      if (made && (made.width < LEAST || made.height < LEAST)) {
        letGo();
        return;
      }
      release();
      if (moves !== null) {
        edit.settle();
        ondone(moves);
      }
    };

    const cancel = (event: PointerEvent) => {
      if (hold?.pointer === event.pointerId) {
        letGo();
      }
    };

    const release = () => {
      hold = null;
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", lift);
      window.removeEventListener("pointercancel", cancel);
    };

    /** As if it was never pressed. */
    const letGo = () => {
      const drawing = hold?.moves != null;
      release();
      if (drawing) {
        edit.abandon();
      }
    };

    frame.addEventListener("pointerdown", press);
    frame.addEventListener(PINCH, letGo);
    return () => {
      frame.removeEventListener("pointerdown", press);
      frame.removeEventListener(PINCH, letGo);
      letGo();
    };
  };
}
