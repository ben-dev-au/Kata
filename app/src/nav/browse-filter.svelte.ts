// SPDX-License-Identifier: AGPL-3.0-or-later
// What Browse is showing: kept while you go elsewhere, and set by other
// pages ("Search this deck").
import type { CardState } from "../core/api";

export class BrowseFilter {
  text = $state("");
  state = $state<CardState | null>(null);
  deck = $state<string | null>(null);
  /** Showing the drafts and suggested changes waiting, instead of the cards. */
  drafts = $state(false);
  /** Bumped to ask Browse to focus its search field. */
  focusAsked = $state(0);
  /** The last request Browse acted on. */
  focusDone = 0;

  /** Ask Browse to focus its search field, now if it is shown or when it is. */
  askFocus(): void {
    this.focusAsked += 1;
  }

  /** Show every card in `deck`, nothing else filtered. */
  onlyDeck(deck: string): void {
    this.text = "";
    this.state = null;
    this.deck = deck;
    this.drafts = false;
  }

  /** Show what `text` finds, as another app asked. */
  search(text: string): void {
    this.text = text;
    this.state = null;
    this.deck = null;
    this.drafts = false;
  }
}
