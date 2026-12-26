// SPDX-License-Identifier: AGPL-3.0-or-later
// Looking closer at a picture by hand: two fingers zoom and move it, and so
// does a trackpad; one finger or the mouse moves it once it is zoomed, if
// nothing else is done with one.
import { moved, WHOLE, zoomed, type View } from "./zoom";

/** Sent up from a picture as two fingers take hold of it: whatever one finger had begun is off. */
export const PINCH = "katapinch";

export interface Zoomable {
  view: () => View;
  look: (view: View) => void;
  /** Whether one finger moves the picture, when zoomed. */
  one: () => boolean;
}

interface Point {
  x: number;
  y: number;
}

export function zoomGestures({ view, look, one }: Zoomable) {
  return (frame: HTMLElement) => {
    const down = new Map<number, Point>();
    /**
     * Where the fingers and the picture were when these fingers took hold: each move is measured from there, so none is lost at an edge.
     * Not read from `view` here: an attachment that did would be made again at each change.
     */
    let began = { x: 0, y: 0, apart: 0, view: WHOLE };

    /** A point on the screen as parts of the frame. */
    const part = (x: number, y: number): Point => {
      const at = frame.getBoundingClientRect();
      return { x: (x - at.left) / Math.max(1, at.width), y: (y - at.top) / Math.max(1, at.height) };
    };
    /** The middle of the fingers, and how far apart they are. */
    function held() {
      const [a, b] = [...down.values()];
      if (!a) return { x: 0, y: 0, apart: 0 };
      return b ? { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, apart: Math.hypot(a.x - b.x, a.y - b.y) } : { ...a, apart: 0 };
    }
    const hold = () => (began = { ...held(), view: view() });

    const press = (event: PointerEvent) => {
      if (event.button > 0 || down.size === 2) {
        return;
      }
      if (down.size === 0) {
        window.addEventListener("pointermove", move);
        window.addEventListener("pointerup", lift);
        window.addEventListener("pointercancel", lift);
      }
      down.set(event.pointerId, { x: event.clientX, y: event.clientY });
      hold();
      if (down.size === 2) {
        frame.dispatchEvent(new CustomEvent(PINCH, { bubbles: true }));
        event.stopPropagation();
      } else if (one() && view().z > 1) {
        event.stopPropagation();
      }
    };

    const move = (event: PointerEvent) => {
      const was = down.get(event.pointerId);
      if (!was) {
        return;
      }
      // A mouse let go out of sight (the window lost focus) holds nothing.
      if (event.pointerType === "mouse" && event.buttons === 0) {
        lift(event);
        return;
      }
      was.x = event.clientX;
      was.y = event.clientY;
      const pinching = down.size === 2;
      if (!pinching && !(one() && view().z > 1)) {
        return;
      }
      const now = held();
      const [from, to] = [part(began.x, began.y), part(now.x, now.y)];
      const grown = pinching && began.apart > 0 ? zoomed(began.view, now.apart / began.apart, from.x, from.y) : began.view;
      look(moved(grown, to.x - from.x, to.y - from.y));
    };

    const lift = (event: PointerEvent) => {
      down.delete(event.pointerId);
      hold();
      if (down.size === 0) {
        stop();
      }
    };

    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", lift);
      window.removeEventListener("pointercancel", lift);
    };

    /** A trackpad's pinch comes as a wheel turned with Control held. */
    const wheel = (event: WheelEvent) => {
      const now = view();
      const { x, y } = part(event.clientX, event.clientY);
      const at = frame.getBoundingClientRect();
      const next = event.ctrlKey ? zoomed(now, Math.exp(-event.deltaY / 100), x, y) : moved(now, -event.deltaX / Math.max(1, at.width), -event.deltaY / Math.max(1, at.height));
      const same = next.z === now.z && next.x === now.x && next.y === now.y;
      // At its edge the page scrolls on; a pinch never zooms the page itself.
      if (event.ctrlKey || !same) {
        event.preventDefault();
      }
      if (!same) {
        look(next);
      }
    };

    /** Two fingers are the picture's, never a scroll. */
    const touch = (event: TouchEvent) => {
      if (event.touches.length > 1 && event.cancelable) {
        event.preventDefault();
      }
    };

    frame.addEventListener("pointerdown", press);
    frame.addEventListener("wheel", wheel, { passive: false });
    frame.addEventListener("touchmove", touch, { passive: false });
    return () => {
      frame.removeEventListener("pointerdown", press);
      frame.removeEventListener("wheel", wheel);
      frame.removeEventListener("touchmove", touch);
      stop();
    };
  };
}
