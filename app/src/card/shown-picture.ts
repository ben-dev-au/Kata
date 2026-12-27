// SPDX-License-Identifier: AGPL-3.0-or-later
// A picture card's picture, read out of the core's HTML once that is
// sanitised (docs/rendering.md), for `Picture.svelte` to draw.
import type { BoxForm } from "./picture";
import { hintText, sanitise } from "./sanitise";

export interface ShownBox {
  /** The questions it is asked in; none for a label or a plain cover. */
  readonly numbers: readonly number[];
  readonly form: BoxForm;
  /** Percentages of the picture's own width and height. */
  readonly left: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  /** Degrees clockwise about its top left corner. */
  readonly turn: number;
  /** A polygon's corners, as an SVG's `points` in a box 100 by 100. */
  readonly points: string;
  readonly covers: boolean;
  readonly name: string;
}

export interface ShownPicture {
  readonly src: string | null;
  readonly alt: string;
  readonly boxes: readonly ShownBox[];
}

function boxOf(el: HTMLElement): ShownBox | null {
  const { box, form, at, turn, points, covers, name } = el.dataset;
  const [left, top, width, height] = (at ?? "").split(" ").map(Number);
  if (form === undefined || left === undefined || top === undefined || width === undefined || height === undefined) {
    return null;
  }
  return {
    numbers: box === undefined ? [] : box.split(" ").map(Number),
    form: form as BoxForm,
    left,
    top,
    width,
    height,
    turn: Number(turn ?? 0),
    points: points ?? "",
    covers: covers !== undefined,
    name: hintText(name ?? ""),
  };
}

/** Sanitised HTML `clean` without its picture, and the picture; `null` when it has none. */
export function takePicture(clean: string): { html: string; picture: ShownPicture | null } {
  if (!clean.includes("kata-picture")) {
    return { html: clean, picture: null };
  }
  const page = document.createElement("template");
  page.innerHTML = clean;
  const found = page.content.querySelector(".kata-picture");
  if (!found) {
    return { html: clean, picture: null };
  }
  found.remove();
  const image = found.querySelector("img");
  const boxes = [...found.querySelectorAll<HTMLElement>(".kata-box")].map(boxOf).filter((b) => b !== null);
  return { html: page.innerHTML, picture: { src: image?.getAttribute("src") ?? null, alt: image?.getAttribute("alt") ?? "", boxes } };
}

/** The names of the boxes question `number` asks in the core's `html`, each once; `null` when it has no picture. */
export function namesAsked(html: string, number: number): string[] | null {
  const { picture } = takePicture(sanitise(html));
  return picture && namesIn(picture.boxes, number);
}

/** The names of the boxes question `number` asks, each once, in order. */
export function namesIn(boxes: readonly { numbers: readonly number[]; name: string }[], number: number): string[] {
  return [...new Set(boxes.filter((b) => b.numbers.includes(number) && b.name !== "").map((b) => b.name))];
}
