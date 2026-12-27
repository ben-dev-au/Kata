// SPDX-License-Identifier: AGPL-3.0-or-later
// A card as the editor holds it while it's written: its type's labels, the
// wrong options one per line, and only what changed going to the core.
import { expect, test } from "vitest";
import type { EditableCard } from "../core/api";
import { MAX_CHOICES, afterAdding, changesFrom, choicesOf, draftOf, EMPTY, inputOf, KINDS, kindOf, overChoices, readyToAdd, stillNeeds, studiedNumbers } from "./draft";

test("each_type_has_its_names", () => {
  expect(KINDS.map((k) => k.name)).toEqual(["Basic", "Reversed", "Cloze", "Typed", "Multiple choice", "Picture"]);
  expect(kindOf("cloze").front).toBe("Text");
  expect(kindOf("multiple_choice").back).toBe("Right answer");
  expect(kindOf("typed").back).toBe("Answer");
});

test("wrong_options_are_one_per_line_up_to_eight", () => {
  expect(choicesOf(" Quito \n\n  La Paz\n")).toEqual(["Quito", "La Paz"]);
  const ten = Array.from({ length: 10 }, (_, i) => `Option ${String(i + 1)}`).join("\n");
  expect(choicesOf(ten)).toHaveLength(MAX_CHOICES);
  expect(MAX_CHOICES).toBe(8);
  expect(overChoices(ten)).toBe(true);
  expect(overChoices(ten.split("\n").slice(0, 8).join("\n\n"))).toBe(false);
});

test("only_a_multiple_choice_card_keeps_its_options", () => {
  const draft = { ...EMPTY, kind: "basic" as const, front: "F", back: "B", choices: "x\ny" };
  expect(inputOf(draft)).toEqual({ kind: "basic", front: "F", back: "B", extra: "", choices: [], tags: [] });
  expect(inputOf({ ...draft, kind: "multiple_choice" }).choices).toEqual(["x", "y"]);
});

test("a_card_read_back_is_a_draft_again", () => {
  const card: EditableCard = { id: "i", deck: "d", kind: "multiple_choice", front: "Q", back: "A", extra: "E", choices: ["x", "y"], nice: false, tags: ["t"], studied: [], seen: "s" };
  expect(draftOf(card)).toEqual({ kind: "multiple_choice", front: "Q", back: "A", extra: "E", choices: "x\ny", nice: false, tags: ["t"] });
  expect(draftOf({ ...card, nice: true }).nice).toBe(true);
});

test("only_what_changed_is_sent", () => {
  const before = { kind: "multiple_choice" as const, front: "Q", back: "A", extra: "", choices: "x\ny", nice: false, tags: ["t"] };
  expect(changesFrom(before, before)).toEqual({});
  expect(changesFrom(before, { ...before, nice: true })).toEqual({ nice: true });
  expect(changesFrom(before, { ...before, tags: ["t", "u"] })).toEqual({ tags: ["t", "u"] });
  expect(changesFrom(before, { ...before, tags: [] })).toEqual({ tags: [] });
  expect(changesFrom(before, { ...before, back: "B" })).toEqual({ back: "B" });
  expect(changesFrom(before, { ...before, kind: "basic" })).toEqual({ kind: "basic", choices: [] });
  // Blank lines are not a change to the options.
  expect(changesFrom(before, { ...before, choices: "x\n\ny\n" })).toEqual({});
  expect(changesFrom(before, { ...before, choices: "x\nz" })).toEqual({ choices: ["x", "z"] });
});

test("a_card_can_be_added_once_it_asks_something", () => {
  expect(readyToAdd({ ...EMPTY, front: "  " })).toBe(false);
  expect(readyToAdd({ ...EMPTY, front: "Q" })).toBe(true);
  expect(readyToAdd({ ...EMPTY, kind: "cloze", front: "No cloze here" })).toBe(false);
  expect(readyToAdd({ ...EMPTY, kind: "cloze", front: "{{c1::Yes}}" })).toBe(true);
});

test("typed after Add is kept as the next card's start; the rest clears", () => {
  const sent = { ...EMPTY, kind: "reversed" as const, front: "Perro", back: "Dog" };
  expect(afterAdding(sent, sent)).toEqual({ ...EMPTY, kind: "reversed" });
  expect(afterAdding(sent, { ...sent, front: "PerroGa" })).toEqual({ ...EMPTY, kind: "reversed", front: "Ga" });
  // Changed some other way (a selection typed over): kept whole.
  expect(afterAdding(sent, { ...sent, back: "Cat" })).toEqual({ ...EMPTY, kind: "reversed", back: "Cat" });
});

test("after_adding_only_what_was_typed_is_kept_wherever_the_cursor_was", () => {
  const sent = { ...EMPTY, kind: "basic" as const, front: "Perro", back: "Dog" };
  // Typed before the text, in the middle, and at the end of a field.
  expect(afterAdding(sent, { ...sent, front: "GatoPerro" }).front).toBe("Gato");
  expect(afterAdding(sent, { ...sent, front: "PeXrro" }).front).toBe("X");
  expect(afterAdding(sent, { ...sent, front: "PPerro" }).front).toBe("P");
  expect(afterAdding(sent, { ...sent, front: "Perroo" }).front).toBe("o");
  // Only deleted: nothing of the last card stays.
  expect(afterAdding(sent, { ...sent, front: "Perr" }).front).toBe("");
  // Typed over (selected, then a new word): kept whole, even sharing letters.
  expect(afterAdding(sent, { ...sent, front: "Gato" }).front).toBe("Gato");
  expect(afterAdding(sent, { ...sent, front: "Pato" }).front).toBe("Pato");
  expect(afterAdding(sent, { ...sent, back: "Dig" }).back).toBe("Dig");
  // An emoji typed before another is never split in half.
  const smile = { ...sent, front: "\u{1F600}" };
  expect(afterAdding(smile, { ...smile, front: "\u{1F603}\u{1F600}" }).front).toBe("\u{1F603}");
});

test("the_next_card_keeps_the_type_and_tags", () => {
  const sent = { ...EMPTY, kind: "cloze" as const, front: "{{c1::a}}", tags: ["exam"] };
  expect(afterAdding(sent, sent)).toEqual({ ...EMPTY, kind: "cloze", tags: ["exam"] });
});

const BOX = "{{c1::image-occlusion:rect:left=.1:top=.1:width=.2:height=.1:oi=1}}";
const pictured = (front: string) => ({ ...EMPTY, kind: "picture" as const, front });

test("what_a_picture_card_still_needs_is_said", () => {
  expect(stillNeeds(pictured(""))).toBe("Add a picture first.");
  expect(stillNeeds(pictured("What is this?"))).toBe("Add a picture first.");
  expect(stillNeeds(pictured("![](media/a.png)"))).toBe("Cover a part of the picture first.");
  expect(stillNeeds(pictured(`![](media/a.png)\n\n${BOX}`))).toBeNull();
});

test("a_picture_card_added_leaves_no_picture_for_the_next", () => {
  const sent = pictured(`Which?\n\n![](media/a.png)\n\n${BOX}`);
  expect(afterAdding(sent, sent)).toMatchObject({ kind: "picture", front: "" });
  // Typed, or another picture chosen, while it was being written: the start of the next.
  expect(afterAdding(sent, pictured(`Which? Next\n\n![](media/a.png)\n\n${BOX}`)).front).toBe(" Next");
  expect(afterAdding(sent, pictured(`Which?\n\n![](media/b.png)\n\n${BOX}`)).front).toBe("![](media/b.png)");
});

test("the_questions_studied_are_the_numbered_ones", () => {
  expect(studiedNumbers(["front", "back", "c3", "c12"])).toEqual([3, 12]);
});

test("keeps boxes drawn on another picture while the card was being added", () => {
  const box = (n: number, left: number) => `{{c${String(n)}::image-occlusion:rect:left=${String(left)}:top=.2:width=.1:height=.1:oi=1}}`;
  const front = (src: string, ...boxes: string[]) => `Which?\n\n![](media/${src})\n\n${boxes.join("\n")}`;
  const sent = { ...EMPTY, kind: "picture" as const, front: front("a.png", box(1, 0.1)) };
  expect(afterAdding(sent, { ...sent, front: front("b.png", box(1, 0.1), box(2, 0.5)) }).front).toBe(`![](media/b.png)\n\n${box(1, 0.5).replace("0.5", ".5")}`);
  expect(afterAdding(sent, sent).front).toBe("");
});

test("keeps_boxes_drawn_on_the_same_picture_while_the_card_was_being_added", () => {
  const box = (n: number, left: number, name = "") => `{{c${String(n)}::image-occlusion:rect:left=${String(left)}:top=.2:width=.1:height=.1${name === "" ? "" : `:name=${name}`}:oi=1}}`;
  const front = (...boxes: string[]) => `Which?\n\n![A cell](media/a.png)\n\n${boxes.join("\n")}`;
  const sent = { ...EMPTY, kind: "picture" as const, front: front(box(1, 0.1), box(2, 0.3)) };
  const next = afterAdding(sent, { ...sent, front: front(box(1, 0.1), box(2, 0.3), box(3, 0.5, "Wall")) }).front;
  expect(next).toBe(`![A cell](media/a.png)\n\n${box(1, 0.5, "Wall").replace("0.5", ".5")}`);
  // One only moved or named since is the added card's still.
  expect(afterAdding(sent, { ...sent, front: front(box(1, 0.2), box(2, 0.3, "Sap")) }).front).toBe("");
  // One taken out since leaves the others under lower numbers.
  expect(afterAdding(sent, { ...sent, front: front(box(1, 0.3)) }).front).toBe("");
});
