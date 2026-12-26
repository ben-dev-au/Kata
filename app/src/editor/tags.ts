// SPDX-License-Identifier: AGPL-3.0-or-later
// Tags as they are typed: one word each, so a space, comma or new line ends
// one. `a::b` is `b` under `a`.
import { MAX_TAG } from "../core/api";
import { lowerText } from "../core/sort-key";

/** Control characters, and those that reorder the text around them: a tag holds none. */
const HIDDEN = /[\p{Cc}\u202A-\u202E\u2066-\u2069]/gu;
const BETWEEN = /[\s,]+/u;

/** The tags typed as `text`, and those too long to take. */
export function typedTags(text: string): { tags: string[]; tooLong: string[] } {
  const all = text
    .split(BETWEEN)
    .map((tag) => tag.replace(HIDDEN, ""))
    .filter((tag) => tag !== "");
  const fits = (tag: string) => [...tag].length <= MAX_TAG;
  return { tags: all.filter(fits), tooLong: all.filter((tag) => !fits(tag)) };
}

/** `tags` with what is typed taken as tags too, and what is left typed: those too long, to be shortened. */
export function taking(tags: readonly string[], typed: string): { tags: string[]; left: string } {
  const taken = typedTags(typed);
  return { tags: withTags(tags, taken.tags), left: taken.tooLong.join(" ") };
}

/** Whether what is typed ends a tag. */
export function endsTag(text: string): boolean {
  return BETWEEN.test(text);
}

/** `tags` with `more` after them, each once whatever its case. */
export function withTags(tags: readonly string[], more: readonly string[]): string[] {
  const held = new Set(tags.map((t) => lowerText(t)));
  const all = [...tags];
  for (const tag of more) {
    if (held.has(lowerText(tag))) continue;
    held.add(lowerText(tag));
    all.push(tag);
  }
  return all;
}

/** Tags to offer: those holding what is typed, not on the card already, at most `most`. */
export function offeredTags(used: readonly string[], tags: readonly string[], typed: string, most: number): string[] {
  const held = new Set(tags.map((t) => lowerText(t)));
  const part = lowerText(typed.trim());
  return used.filter((t) => !held.has(lowerText(t)) && lowerText(t).includes(part)).slice(0, most);
}
