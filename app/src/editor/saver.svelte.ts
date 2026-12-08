// SPDX-License-Identifier: AGPL-3.0-or-later
// Saving a card that's open to edit: half a second after typing stops, or
// at once on leaving. Each save goes from the stamp of the last read or
// save, so a change made elsewhere meanwhile is never overwritten: the
// saver stops, holds their card, and waits to be told which to keep.
import { isGone, type CardEdit, type CoreApi, type EditableCard } from "../core/api";
import { changesFrom, draftOf, type Draft } from "./draft";

export const SAVE_DELAY_MS = 500;

/** What adding to, or moving a card into, a deck deleted elsewhere says. */
export const DECK_GONE = "That deck has been deleted, perhaps on another device. Choose another deck.";

/**
 * `waiting`: a change is due to save; `changedElsewhere` and `gone` stop
 * saving until resolved; `failed` tries again on the next change;
 * `deckGone`: the deck it was moving to was deleted, and saving waits for
 * another deck to be chosen.
 */
export type SaveState = "saved" | "waiting" | "saving" | "changedElsewhere" | "gone" | "deckGone" | "failed";

export class CardSaver {
  state = $state<SaveState>("saved");
  /** The card as changed elsewhere, while that waits to be resolved. */
  theirs = $state.raw<EditableCard | null>(null);
  readonly #core: CoreApi;
  readonly #id: string;
  #seen: string;
  #saved: Draft;
  #savedDeck: string;
  #draft: Draft;
  #deck: string;
  /** The deck found deleted, while `deckGone`. */
  #goneDeck: string | null = null;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** The save under way, or the last one; saves run one after another. */
  #running: Promise<void> = Promise.resolve();

  readonly #ondeckgone: () => void;

  /** `ondeckgone`: the deck it was moving to was deleted; read the decks again. */
  constructor(core: CoreApi, card: EditableCard, ondeckgone: () => void = () => undefined) {
    this.#core = core;
    this.#ondeckgone = ondeckgone;
    this.#id = card.id;
    this.#seen = card.seen;
    this.#saved = draftOf(card);
    this.#draft = this.#saved;
    this.#savedDeck = card.deck;
    this.#deck = card.deck;
  }

  /** The deck the card is in, or is moving to. */
  get deck(): string {
    return this.#deck;
  }

  get #stopped(): boolean {
    return this.state === "changedElsewhere" || this.state === "gone";
  }

  /** Still aimed at the deck found deleted: nothing is sent until another is chosen. */
  get #atGoneDeck(): boolean {
    return this.state === "deckGone" && this.#deck === this.#goneDeck;
  }

  /** The card now reads `draft`, in `deck`: save it after a pause. */
  change(draft: Draft, deck: string): void {
    this.#draft = draft;
    this.#deck = deck;
    if (this.#stopped || this.#atGoneDeck) {
      return;
    }
    if (this.#edit() === null) {
      this.#clear();
      if (this.state === "waiting" || this.state === "failed" || this.state === "deckGone") {
        this.state = "saved";
      }
      return;
    }
    this.state = "waiting";
    this.#schedule();
  }

  /** Save now whatever is waiting, after any save under way. */
  flush(): Promise<void> {
    this.#clear();
    this.#running = this.#running.then(() => this.#save());
    return this.#running;
  }

  /** Save this window's card over the one changed elsewhere. */
  keepMine(): Promise<void> {
    const theirs = this.theirs;
    if (theirs === null) {
      return this.#running;
    }
    this.#from(theirs);
    return this.flush();
  }

  /** Drop this window's changes for the card as changed elsewhere; what to show now. */
  useTheirs(): Draft {
    const theirs = this.theirs;
    if (theirs !== null) {
      this.#from(theirs);
      this.#draft = this.#saved;
      this.#deck = this.#savedDeck;
    }
    return this.#draft;
  }

  /** Stop the pending timer; a save under way still finishes. */
  dispose(): void {
    this.#clear();
  }

  #from(card: EditableCard): void {
    this.#seen = card.seen;
    this.#saved = draftOf(card);
    this.#savedDeck = card.deck;
    this.theirs = null;
    this.state = "saved";
  }

  #edit(): CardEdit | null {
    const edit = changesFrom(this.#saved, this.#draft);
    if (this.#deck !== this.#savedDeck) {
      edit.deck = this.#deck;
    }
    return Object.keys(edit).length === 0 ? null : edit;
  }

  async #save(): Promise<void> {
    const edit = this.#edit();
    // A save queued behind a move found refused waits with it.
    if (this.#stopped || this.#atGoneDeck || edit === null) {
      return;
    }
    const draft = this.#draft;
    const deck = this.#deck;
    this.state = "saving";
    try {
      const outcome = await this.#core.editCard(this.#id, this.#seen, edit);
      if (outcome.kind === "saved") {
        this.#seen = outcome.seen;
        this.#saved = draft;
        this.#savedDeck = deck;
        if (this.#edit() === null) {
          this.state = "saved";
        } else {
          this.state = "waiting";
          this.#schedule();
        }
      } else if (outcome.kind === "changedElsewhere") {
        this.theirs = outcome.card;
        this.state = "changedElsewhere";
      } else {
        this.state = "gone";
      }
    } catch (error) {
      if (isGone(error)) {
        this.#goneDeck = deck;
        if (this.#deck === deck) {
          // Typing meanwhile still names that deck: it waits for another.
          this.state = "deckGone";
          this.#clear();
        } else if (this.#edit() === null) {
          // Another deck was chosen meanwhile, and nothing is left to save.
          this.state = "saved";
        } else {
          this.state = "waiting";
          this.#schedule();
        }
        this.#ondeckgone();
      } else {
        this.state = "failed";
      }
    }
  }

  #schedule(): void {
    this.#clear();
    this.#timer = setTimeout(() => void this.flush(), SAVE_DELAY_MS);
  }

  #clear(): void {
    clearTimeout(this.#timer);
    this.#timer = undefined;
  }
}
