// SPDX-License-Identifier: AGPL-3.0-or-later
// A checkbox that shows what is so, and not only what was pressed: a press
// that comes to nothing is put back. While what it changes is `waiting` to
// be told, it shows the press.
import type { ActionReturn } from "svelte/action";
import type { Tick } from "../core/api";

export interface Ticked {
  readonly tick: Tick;
  readonly waiting: boolean;
}

export function ticked(box: HTMLInputElement, now: Ticked): ActionReturn<Ticked> {
  let pressed = false;
  const press = () => (pressed = true);
  const show = ({ tick, waiting }: Ticked) => {
    if (waiting && pressed) return;
    pressed = false;
    box.checked = tick === "on";
    box.indeterminate = tick === "some";
  };
  box.addEventListener("change", press);
  show(now);
  return { update: show, destroy: () => { box.removeEventListener("change", press); } };
}
