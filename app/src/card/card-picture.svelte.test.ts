// SPDX-License-Identifier: AGPL-3.0-or-later
// A picture card as it is shown: what is asked, what is covered, and that
// nothing gives an answer away before it shows.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test } from "vitest";
import type { Ask } from "./ask";
import CardHtml from "./CardHtml.svelte";
import { namesAsked } from "./shown-picture";
import { sanitise } from "./sanitise";

const NAME = `${"a".repeat(64)}.png`;
const box = (n: string, name: string, more = ' data-covers=""') =>
  `<span class="kata-box"${n === "" ? "" : ` data-box="${n}"`} data-form="rect" data-at="10 20 30 5"${more} data-name="${name}"></span>`;
const picture = (...boxes: string[]) => `<p>Which part?</p>\n<div class="kata-picture"><img src="media/${NAME}" alt="A cell">${boxes.join("")}</div>\n`;
const CELL = picture(box("1", "Nucleus"), box("2", "Vacuole"), box("2 3", "Sap"));

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const undo of cleanup) undo();
  cleanup = [];
});

function show(html: string, asked: Ask | null, plain = false) {
  const target = document.createElement("div");
  document.body.append(target);
  const props = $state({ html, ask: asked, plain });
  const card = mount(CardHtml, { target, props });
  flushSync();
  cleanup.push(() => {
    void unmount(card);
    target.remove();
  });
  return { target, props };
}

const looks = (target: HTMLElement) => [...target.querySelectorAll<HTMLElement>("[data-look]:not([data-look=mark])")].map((b) => b.dataset["look"]);
const button = (target: HTMLElement, words: string) => [...target.querySelectorAll("button")].find((b) => b.textContent === words);

test("the asked part is marked and the others are covered, until the answer shows", () => {
  const { target, props } = show(CELL, { cloze: 1, shown: false });
  expect(target.querySelector("p")?.textContent).toBe("Which part?");
  expect(target.querySelector("img")?.getAttribute("src")).toContain(NAME);
  expect(looks(target)).toEqual(["asked", "covered", "covered"]);
  expect(button(target, "Show the others")).toBeUndefined();
  props.ask = { cloze: 1, shown: true };
  flushSync();
  expect(looks(target)).toEqual(["shown", "covered", "covered"]);
  button(target, "Show the others")?.click();
  flushSync();
  expect(looks(target)).toEqual(["shown"]);
  button(target, "Cover the others")?.click();
  flushSync();
  expect(looks(target)).toEqual(["shown", "covered", "covered"]);
});

test("joined boxes are asked together, and one box can be in two questions", () => {
  expect(looks(show(CELL, { cloze: 2, shown: false }).target)).toEqual(["covered", "asked", "asked"]);
  expect(looks(show(CELL, { cloze: 3, shown: false }).target)).toEqual(["covered", "covered", "asked"]);
});

test("a card that covers only what it asks leaves the others open", () => {
  const { target } = show(picture(box("1", "Nucleus", ""), box("2", "Vacuole", "")), { cloze: 1, shown: true });
  expect(looks(target)).toEqual(["shown"]);
  expect(button(target, "Show the others")).toBeUndefined();
});

test("no name is anywhere on the page before the answer shows", () => {
  const { target } = show(CELL, { cloze: 1, shown: false });
  for (const name of ["Nucleus", "Vacuole", "Sap"]) {
    expect(target.innerHTML).not.toContain(name);
  }
  expect(target.querySelector('[data-look="asked"]')?.getAttribute("aria-label")).toBe("The part being asked, covered");
});

test("zoom stays when the answer shows, and goes to the part asked", () => {
  const { target, props } = show(CELL, { cloze: 1, shown: false });
  const sheet = target.querySelector<HTMLElement>("[data-picture-sheet]");
  button(target, "Zoom in")?.click();
  flushSync();
  const zoomed = sheet?.style.transform;
  expect(zoomed).toContain("scale(2)");
  props.ask = { cloze: 1, shown: true };
  flushSync();
  expect(target.querySelector<HTMLElement>("[data-picture-sheet]")).toBe(sheet);
  expect(sheet?.style.transform).toBe(zoomed);
  button(target, "Whole picture")?.click();
  flushSync();
  expect(sheet?.style.transform).not.toContain("scale(2)");
});

test("a card only being read numbers its boxes and lists their names", () => {
  const { target } = show(CELL, null);
  expect(looks(target)).toEqual(["read", "read", "read"]);
  expect([...target.querySelectorAll("[data-picture-names] li")].map((l) => l.textContent.replace(/\s+/g, " ").trim())).toEqual(["1 Nucleus", "2 Vacuole, Sap", "3 Sap"]);
});

test("inside a button there are no buttons", () => {
  expect(show(CELL, { cloze: 1, shown: false }, true).target.querySelector("button")).toBeNull();
});

test("the names asked are those of that question", () => {
  expect(namesAsked(CELL, 2)).toEqual(["Vacuole", "Sap"]);
  expect(namesAsked(picture(box("1", "")), 1)).toEqual([]);
  expect(namesAsked("<p>No picture</p>", 1)).toBeNull();
});

test("a name says anything, and is only ever text", () => {
  const { target } = show(picture(box("1", "&lt;b&gt;--&gt;note: x&lt;/style&gt;")), null);
  expect(target.querySelector("[data-picture-names]")?.textContent).toContain("<b>-->note: x</style>");
});

test("a box says nothing but what the core writes", () => {
  const cleaned = (attributes: string) => sanitise(`<div class="kata-picture"><span class="kata-box" ${attributes}></span></div>`);
  for (const bad of ['data-box="0"', 'data-box="1,2"', 'data-box="70000"', 'data-form="script"', 'data-at="1 2 3"', 'data-at="1 2 3 url(x)"', 'data-at="1 2 3 1e9"', 'data-turn="x"', 'data-points="0 0 1"', 'data-points="0 0 0 0 0 900"', 'style="left:0"']) {
    expect(cleaned(bad), bad).toBe('<div class="kata-picture"><span class="kata-box"></span></div>');
  }
  const good = 'data-box="1 2" data-form="polygon" data-at="-4.2 27 12.6 5.6" data-turn="45" data-points="0 0 100 0 50 100" data-covers=""';
  expect(cleaned(good)).toBe(`<div class="kata-picture"><span class="kata-box" ${good}></span></div>`);
  // As large as the core reads one: an oval over the whole of a picture, and more; a label twice over.
  for (const large of ['data-at="-100 -100 600 600"', 'data-at="0 0 0 900"']) {
    expect(cleaned(large)).toContain(large);
  }
  expect(sanitise('<p data-box="1" class="kata-box">x</p>')).toBe("<p>x</p>");
});

test("a box with no place or form isn't drawn", () => {
  expect(looks(show(picture('<span class="kata-box" data-box="1"></span>', box("1", "A")), { cloze: 1, shown: false }).target)).toEqual(["asked"]);
});
