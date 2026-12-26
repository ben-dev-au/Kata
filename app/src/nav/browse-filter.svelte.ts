// SPDX-License-Identifier: AGPL-3.0-or-later
// What Browse is showing: kept while you go elsewhere, and set by the
// sidebar's field and other apps.
import { NO_FILTER, type CardFilter } from "../list/filter";

export class BrowseFilter {
  text = $state("");
  filter = $state.raw<CardFilter>(NO_FILTER);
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

  /** Show what `text` finds, as another app asked. */
  search(text: string): void {
    this.text = text;
    this.filter = NO_FILTER;
    this.drafts = false;
  }
}
