// SPDX-License-Identifier: AGPL-3.0-or-later
// The core's answer rules (`crates/kata-core/src/answer.rs`), for `FakeCore`
// only: the app always asks the core. Both run the cases in
// `typed-cases.json`, so they agree on those. Plain text here covers what
// the fake's cards hold (plain lines, or one code span), not all Markdown.
import type { Accents, CardKind } from "./api";
import { fold } from "./fake-fold";

/** The longest answer asked, in characters. */
export const ANSWER_CHARS = 60;

export interface Answer {
  text: string;
  /** Written as code (in backticks): it must be typed exactly. */
  code: boolean;
}

const CLOZE = /\{\{c([1-9]\d*)::(.*?)\}\}/gs;
const CODE = /^`([^`]+)`$/;

/** The cloze numbers a front asks, in order, once each. */
export function clozeNumbers(front: string): number[] {
  const numbers = [...front.matchAll(CLOZE)].map((m) => Number(m[1]));
  return [...new Set(numbers)].sort((a, b) => a - b);
}

/**
 * Each place cloze `n` hides, its hint (after the last `::`) left out. In
 * code or maths the card shows every `::` as written, so it is all answer;
 * here a cloze opening straight after a backtick or `$` is taken as one.
 */
function clozeAnswers(front: string, n: number): string[] {
  return [...front.matchAll(CLOZE)]
    .filter((m) => Number(m[1]) === n)
    .map((m) => {
      const content = m[2] ?? "";
      const literal = ["`", "$"].includes(front[m.index - 1] ?? "");
      const hint = content.lastIndexOf("::");
      return literal || hint < 0 ? content : content.slice(0, hint);
    });
}

/** A field as plain text: its lines trimmed, empty ones dropped; a lone code span as its code. */
function plain(field: string): Answer {
  const code = CODE.exec(field.trim());
  if (code) {
    return { text: code[1] ?? "", code: true };
  }
  const text = field
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "")
    .join("\n");
  return { text, code: false };
}

/** The answer `fields` make (a cloze's places joined with " … "), if short enough to ask. */
function shortAnswer(fields: string[]): Answer | null {
  const parts = fields.map(plain);
  if (parts.length === 0 || parts.some((p) => p.text === "")) {
    return null;
  }
  const answer: Answer = {
    text: parts.map((p) => p.text).join(" … "),
    code: parts.length === 1 && (parts[0]?.code ?? false),
  };
  const fits = !answer.text.includes("\n") && [...answer.text].length <= ANSWER_CHARS;
  return fits && answerKey(answer) !== "" ? answer : null;
}

/** The plain answer to prompt `key`: the other side, or a cloze's hidden text. */
export function answerOf(kind: CardKind, key: string, front: string, back: string): Answer | null {
  if (key === "front" && kind !== "cloze") {
    return shortAnswer([back]);
  }
  if (key === "back" && kind === "reversed") {
    return shortAnswer([front]);
  }
  const cloze = /^c([1-9]\d*)$/.exec(key);
  if (cloze && kind === "cloze") {
    return shortAnswer(clozeAnswers(front, Number(cloze[1])));
  }
  return null;
}

/** `text` as typed answers are compared. */
function normalised(text: string, accents: Accents): string {
  let out = "";
  for (const c of text.normalize("NFC")) {
    if ("‘’‚‛′".includes(c)) {
      out += "'";
    } else if ("“”„‟″".includes(c)) {
      out += '"';
    } else if (c === "…") {
      out += "...";
    } else if (c === "\uFE0E" || c === "\uFE0F") {
      // An emoji's text or picture form is the same answer.
    } else {
      out += c.toLowerCase();
    }
  }
  if (accents === "ignore") {
    out = fold(out);
  }
  let words = out
    .split(/\s+/)
    .filter((w) => w !== "")
    .join(" ");
  if (words.endsWith(".")) {
    words = words.slice(0, -1);
  }
  return words.trimEnd();
}

/** What answers are told apart by: two with the same key read as one. */
export function answerKey(answer: Answer): string {
  return answer.code ? answer.text : normalised(answer.text, "count");
}

/** Whether `given` is the answer `expected`, by the core's rules. */
export function typedMatches(expected: Answer, given: string, accents: Accents): boolean {
  if (expected.code) {
    let typed = given.trim();
    if (typed.length >= 2 && typed.startsWith("`") && typed.endsWith("`")) {
      typed = typed.slice(1, -1).trim();
    }
    return typed !== "" && typed === expected.text;
  }
  const want = normalised(expected.text, accents);
  return want !== "" && want === normalised(given, accents);
}
