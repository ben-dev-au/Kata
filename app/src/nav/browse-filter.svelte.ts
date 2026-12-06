// SPDX-License-Identifier: AGPL-3.0-or-later
// What Browse is showing: kept while you go elsewhere, and set by other
// pages ("Search this deck").
import type { BrowseQuery, CardState } from "../core/api";

export class BrowseFilter {
  text = $state("");
  state = $state<CardState | null>(null);
  deck = $state<string | null>(null);

  get query(): BrowseQuery {
    return { text: this.text, state: this.state, deck: this.deck };
  }

  /** Show every card in `deck`, nothing else filtered. */
  onlyDeck(deck: string): void {
    this.text = "";
    this.state = null;
    this.deck = deck;
  }
}
