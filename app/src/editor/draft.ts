// SPDX-License-Identifier: AGPL-3.0-or-later
// A card as the editor holds it while it's written. Wrong options are
// edited one per line, as text; the core gets them as a list, and only for
// a multiple-choice card.
import type { CardEdit, CardInput, CardKind, EditableCard } from "../core/api";
import { closeGaps, pictureNumbers, readPicture, writePicture } from "../card/picture";
import { clozeNumbers } from "./cloze";

/** The most wrong options a card keeps. */
export const MAX_CHOICES = 8;

export interface Draft {
  kind: CardKind;
  front: string;
  back: string;
  extra: string;
  /** Wrong options, one per line. */
  choices: string;
  /** Nice to learn by its own mark: can wait when the day is full. */
  nice: boolean;
  tags: readonly string[];
}

export const EMPTY: Readonly<Draft> = { kind: "basic", front: "", back: "", extra: "", choices: "", nice: false, tags: [] };

export interface KindLabels {
  kind: CardKind;
  name: string;
  front: string;
  back: string;
  /** What the type does that its name doesn't say. */
  note: string;
}

export const KINDS: readonly KindLabels[] = [
  { kind: "basic", name: "Basic", front: "Front", back: "Back", note: "" },
  { kind: "reversed", name: "Reversed", front: "Front", back: "Back", note: "Also asks from Back to Front." },
  { kind: "cloze", name: "Cloze", front: "Text", back: "Back", note: "Select words, then press Cloze. Back is shown with the answer." },
  { kind: "typed", name: "Typed", front: "Question", back: "Answer", note: "Only right on the first try counts as right." },
  { kind: "multiple_choice", name: "Multiple choice", front: "Question", back: "Right answer", note: "Wrong options are kept on the card." },
  { kind: "picture", name: "Picture", front: "Question", back: "Back", note: "" },
];

export function kindOf(kind: CardKind): KindLabels {
  return KINDS.find((k) => k.kind === kind) ?? (KINDS[0] as KindLabels);
}

function lines(text: string): string[] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l !== "");
}

/** The wrong options in `text`, one per line, blank lines skipped, the first `MAX_CHOICES`. */
export function choicesOf(text: string): string[] {
  return lines(text).slice(0, MAX_CHOICES);
}

/** Whether `text` holds more options than a card keeps. */
export function overChoices(text: string): boolean {
  return lines(text).length > MAX_CHOICES;
}

export function inputOf(draft: Draft): Required<CardInput> {
  const { kind, front, back, extra } = draft;
  return { kind, front, back, extra, choices: kind === "multiple_choice" ? choicesOf(draft.choices) : [], tags: [...draft.tags] };
}

export function draftOf(card: EditableCard): Draft {
  return { kind: card.kind, front: card.front, back: card.back, extra: card.extra, choices: card.choices.join("\n"), nice: card.nice, tags: card.tags };
}

/** What changed from `before` to `now`, as an edit: a field left out is left as it is. */
export function changesFrom(before: Draft, now: Draft): CardEdit {
  const edit: CardEdit = {};
  const was = inputOf(before);
  const is = inputOf(now);
  if (is.kind !== was.kind) {
    edit.kind = is.kind;
  }
  for (const field of ["front", "back", "extra"] as const) {
    if (is[field] !== was[field]) {
      edit[field] = is[field];
    }
  }
  if (is.choices.join("\n") !== was.choices.join("\n")) {
    edit.choices = is.choices;
  }
  if (now.nice !== before.nice) {
    edit.nice = now.nice;
  }
  if (is.tags.join("\n") !== was.tags.join("\n")) {
    edit.tags = is.tags;
  }
  return edit;
}

/** What the card needs before it asks anything, to be said; `null` once it does. */
export function stillNeeds(draft: Draft): string | null {
  if (draft.kind === "picture") {
    if (readPicture(draft.front).image === null) {
      return "Add a picture first.";
    }
    return pictureNumbers(draft.front).length === 0 ? "Cover a part of the picture first." : null;
  }
  if (draft.front.trim() === "") {
    return `Write the ${kindOf(draft.kind).front.toLowerCase()} first.`;
  }
  return draft.kind === "cloze" && clozeNumbers(draft.front).length === 0 ? "Add a cloze first: select words, then press Cloze." : null;
}

/** Whether the card asks anything yet. */
export function readyToAdd(draft: Draft): boolean {
  return stillNeeds(draft) === null;
}

/** The numbers among the prompt `keys`: a cloze's, or a picture's box's. */
export function studiedNumbers(keys: readonly string[]): number[] {
  return keys.filter((key) => /^c\d+$/.test(key)).map((key) => Number(key.slice(1)));
}

const TEXTS = ["front", "back", "extra", "choices"] as const;

/**
 * What was typed into `was` to make `is`, when all of `was` is still there
 * around it; "" when text was only deleted; all of `is` when it was typed over.
 * Compared by code point, so an emoji is never split.
 */
function typedInto(was: string, is: string): string {
  const [a, b] = [Array.from(was), Array.from(is)];
  const most = Math.min(a.length, b.length);
  let start = 0;
  while (start < most && a[start] === b[start]) {
    start += 1;
  }
  let end = 0;
  while (end < most - start && a[a.length - 1 - end] === b[b.length - 1 - end]) {
    end += 1;
  }
  if (start + end === a.length) {
    return b.slice(start, b.length - end).join("");
  }
  return start + end === b.length ? "" : is;
}

/**
 * The fields once `sent` is added, while `now` is what they hold: what was
 * typed after Add, wherever the cursor was, is the start of the next card,
 * and the rest clears. The type and tags stay: cards written in a run
 * mostly share them.
 */
export function afterAdding(sent: Readonly<Draft>, now: Readonly<Draft>): Draft {
  const next: Draft = { ...EMPTY, kind: now.kind, tags: now.tags };
  for (const key of TEXTS) {
    next[key] = typedInto(sent[key], now[key]);
  }
  if (sent.kind === "picture") {
    next.front = pictureAfter(sent.front, now.front);
  }
  return next;
}

/** A picture card's front as `afterAdding` leaves it: its boxes go, and its picture unless more have been drawn on it; any drawn on another since stay. */
function pictureAfter(sent: string, now: string): string {
  const [was, is] = [readPicture(sent), readPicture(now)];
  const isSame = is.image?.src === was.image?.src;
  const texts = new Set(was.boxes.map((b) => b.text));
  const numbers = new Set(was.boxes.flatMap((b) => b.numbers));
  // One of the added card's may have been moved or named since: on its own picture, a new box is one with a new number.
  const drawn = is.boxes.filter((b) => (isSame ? b.numbers.length > 0 && !b.numbers.some((n) => numbers.has(n)) : !texts.has(b.text)));
  const image = isSame && drawn.length === 0 ? null : is.image;
  return writePicture({ question: typedInto(was.question, is.question), image, boxes: [...closeGaps(drawn)], broken: [] });
}
