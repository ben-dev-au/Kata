// SPDX-License-Identifier: AGPL-3.0-or-later
// A cloze card asks one cloze at a time: its text is blanked (with the hint,
// if it has one) until the answer shows, and every other cloze reads as
// plain text. The marks survive the webview's sanitiser to make that work.
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, test } from "vitest";
import { askedCloze, type Ask } from "./ask";
import CardHtml from "./CardHtml.svelte";
import { sanitise } from "./sanitise";

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const undo of cleanup) undo();
  cleanup = [];
});

function show(html: string, ask: Ask | null): HTMLElement {
  const target = document.createElement("div");
  document.body.append(target);
  const card = mount(CardHtml, { target, props: { html, ask } });
  flushSync();
  cleanup.push(() => {
    void unmount(card);
    target.remove();
  });
  return target;
}

const TWO =
  '<p>The capital is <span class="kata-cloze" data-cloze="1" data-first="">Canberra</span>, on the ' +
  '<span class="kata-cloze" data-cloze="2" data-first="" data-hint="river">Molonglo</span>.</p>';

test("the_cloze_marks_survive_the_webview_sanitiser", () => {
  const kept = sanitise('<span class="kata-cloze" data-cloze="2" data-first="" data-hint="river">x</span>');
  const span = new DOMParser().parseFromString(kept, "text/html").querySelector("span");
  expect(span?.className).toBe("kata-cloze");
  expect(span?.dataset["cloze"]).toBe("2");
  expect(span?.hasAttribute("data-first")).toBe(true);
  expect(span?.dataset["hint"]).toBe("river");
  const div = sanitise('<div class="kata-cloze kata-math" data-cloze="3" data-math-style="display">y</div>');
  expect(div).toContain('data-cloze="3"');
  expect(div).toContain("kata-cloze");
});

test("only_a_cloze_number_is_kept", () => {
  for (const bad of ["x", "0", "1e3", "65536", "2x", "-1", "02"]) {
    expect(sanitise(`<span class="kata-cloze" data-cloze="${bad}">x</span>`), bad).not.toContain("data-cloze");
  }
  expect(sanitise('<span data-first="yes">x</span>')).toContain('data-first=""');
  expect(sanitise('<p data-cloze="1" data-hint="h">x</p>')).not.toContain("data-");
  expect(sanitise('<span data-other="1">x</span>')).not.toContain("data-other");
});

test("the_asked_cloze_is_blanked_with_its_hint", () => {
  const card = show(TWO, { cloze: 2, shown: false });
  expect(card.textContent).not.toContain("Molonglo");
  expect(card.textContent).toContain("[river]");
  expect(card.textContent).toContain("Canberra");
});

test("a_cloze_without_a_hint_is_blanked_with_an_ellipsis", () => {
  const card = show(TWO, { cloze: 1, shown: false });
  expect(card.textContent).not.toContain("Canberra");
  expect(card.textContent).toContain("[…]");
  expect(card.textContent).toContain("Molonglo");
});

test("every_span_of_the_asked_cloze_is_hidden_and_the_blank_shows_once", () => {
  const html =
    '<ul><li><span class="kata-cloze" data-cloze="1" data-first="">one</span></li>' +
    '<li><span class="kata-cloze" data-cloze="1">two</span></li></ul>' +
    '<p><span class="kata-cloze" data-cloze="1" data-first="">three</span></p>';
  const card = show(html, { cloze: 1, shown: false });
  for (const word of ["one", "two", "three"]) expect(card.textContent).not.toContain(word);
  expect(card.textContent?.match(/\[…\]/g)).toHaveLength(2);
});

test("the_answer_shows_marked_once_revealed", () => {
  const card = show(TWO, { cloze: 2, shown: true });
  const shown = card.querySelector(".kata-cloze-shown");
  expect(shown?.textContent).toBe("Molonglo");
  expect(card.textContent).not.toContain("[river]");
  expect(card.querySelectorAll(".kata-cloze-shown")).toHaveLength(1);
});

test("a_hint_is_text_never_markup", () => {
  const html = '<p><span class="kata-cloze" data-cloze="1" data-first="" data-hint="&lt;b&gt;bold&lt;/b&gt;">x</span></p>';
  const card = show(html, { cloze: 1, shown: false });
  expect(card.querySelector("b")).toBeNull();
  expect(card.textContent).toContain("[<b>bold</b>]");
});

test("without_an_ask_every_cloze_reads_plainly", () => {
  const card = show(TWO, null);
  expect(card.textContent).toContain("Canberra");
  expect(card.textContent).toContain("Molonglo");
  expect(card.querySelector(".kata-cloze-shown")).toBeNull();
});

test("a_prompt_key_names_its_cloze", () => {
  expect(askedCloze("c2")).toBe(2);
  expect(askedCloze("c65535")).toBe(65535);
  for (const key of ["front", "back", "c0", "c", "c02", "x2", "c65536", "c123456"]) expect(askedCloze(key), key).toBeNull();
});

test("a_hint_that_looks_like_the_end_of_markup_still_shows", () => {
  // DOMPurify drops any attribute holding these, whatever the tag.
  // It also drops one that reads as an address with an unknown scheme.
  for (const hint of ["x --> y", "a ]> b", "--!>", "</style>", "</textarea>", "100% & 5%", "note: river", "javascript:x"]) {
    const escaped = hint.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
    const card = show(`<p><span class="kata-cloze" data-cloze="1" data-first="" data-hint="${escaped}">x</span></p>`, { cloze: 1, shown: false });
    expect(card.textContent).toBe(`[${hint}]`);
  }
});

test("a_broken_character_in_a_hint_never_stops_the_card_showing", () => {
  // Only a string built in script can hold half a character; the core can't.
  const kept = sanitise('<span class="kata-cloze" data-cloze="1" data-first="" data-hint="a\uD800b">x</span><p>rest</p>');
  expect(kept).toContain("rest");
});
