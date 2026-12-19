// SPDX-License-Identifier: AGPL-3.0-or-later
// How the made-up library names a card where it is listed, as the core does.
import { scanClozes } from "../editor/cloze";
import type { CardKind } from "./api";

/** `text` with each cloze as `[…]`, so a list never gives an answer away. */
export function blankClozes(text: string): string {
  let out = "";
  let at = 0;
  for (const cloze of scanClozes(text)) {
    out += `${text.slice(at, cloze.from)}[…]`;
    at = cloze.to;
  }
  return out + text.slice(at);
}

/** The front to list a card by: a cloze card's answers blanked. */
export function listedFront(card: { kind: CardKind; front: string }): string {
  return card.kind === "cloze" ? blankClozes(card.front) : card.front;
}
