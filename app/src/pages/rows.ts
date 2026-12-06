// SPDX-License-Identifier: AGPL-3.0-or-later
// Rows for decks, shared by the pages that list them.
import type { DeckSummary } from "../core/api";
import type { Router } from "../nav/router.svelte";
import type { Row } from "./Rows.svelte";

export function deckRows(decks: readonly DeckSummary[], router: Router): Row[] {
  return decks.map((deck) => ({
    key: deck.id,
    label: deck.name,
    detail: deck.dueCards > 0 ? `${deck.dueCards.toLocaleString("en-AU")} due` : "Nothing due",
    open: (from) => router.push("deck", { id: deck.id }, from),
  }));
}
