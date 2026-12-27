// SPDX-License-Identifier: AGPL-3.0-or-later
// What the picture's tools and the picture itself share: the shape a drag
// draws, and how far in the picture is looked at.
import type { BoxForm } from "../card/picture";
import { bring, keyed, NO_ROOM, onPart, WHOLE, within, type Room, type View } from "../card/zoom";
import type { Area, PictureEdit } from "./picture-edit.svelte";

export class PictureDesk {
  draws = $state<Extract<BoxForm, "rect" | "ellipse">>("rect");
  view = $state.raw<View>(WHOLE);
  /** How far the picture's frame may grow. */
  room = $state.raw<Room>(NO_ROOM);
  /** The view was last changed by a button: it glides there. */
  glides = $state(false);
  /** A name is being typed: a phone's keyboard has the room its tools take. */
  typing = $state(false);

  /** By hand: it follows at once. */
  look(view: View): void {
    this.glides = false;
    this.view = view;
  }

  /** The frame has another room to grow: the picture still fills it. */
  fit(room: Room): void {
    this.room = room;
    this.view = within(this.view, room);
  }

  /** To `area`, when it is out of sight. */
  show(area: Area, still: boolean): void {
    this.#glide(bring(this.view, area, this.room), still);
  }

  /** By a key: whether it was one that does something here. */
  key(key: string, still: boolean): boolean {
    const next = keyed(this.view, key, this.room);
    if (next) {
      this.#glide(next, still);
    }
    return next !== null;
  }

  #glide(view: View, still: boolean): void {
    this.glides = !still;
    this.view = view;
  }

  /** In on the box chosen, or back to the whole picture. */
  zoom(edit: PictureEdit, still: boolean): void {
    this.glides = !still;
    if (this.view.z > 1) {
      this.view = WHOLE;
      return;
    }
    const box = edit.boxes.find((b) => b.id === edit.selected)?.box;
    this.view = box ? onPart(box.left + box.width / 2, box.top + box.height / 2, this.room) : onPart(0.5, 0.5, this.room);
  }
}
