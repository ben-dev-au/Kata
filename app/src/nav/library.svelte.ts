// SPDX-License-Identifier: AGPL-3.0-or-later
// The library as the screens see it: decks and collections from the core,
// loaded once and looked up by id.
import type { CollectionSummary, CoreApi, DeckSummary } from "../core/api";
import { byId } from "./by-id";

export class Library {
  readonly core: CoreApi;
  decks = $state.raw<readonly DeckSummary[]>([]);
  collections = $state.raw<readonly CollectionSummary[]>([]);
  #decksById = $derived(byId(this.decks));
  #collectionsById = $derived(byId(this.collections));

  constructor(core: CoreApi) {
    this.core = core;
  }

  /** Read the decks and collections; throws as the core does. */
  async load(): Promise<void> {
    const [decks, collections] = await Promise.all([this.core.decks(), this.core.collections()]);
    this.decks = decks;
    this.collections = collections;
  }

  deck(id: string): DeckSummary | undefined {
    return this.#decksById.get(id);
  }

  collection(id: string): CollectionSummary | undefined {
    return this.#collectionsById.get(id);
  }

  /** The decks in `collection`, or in none when it is `null`. */
  decksIn(collection: string | null): DeckSummary[] {
    return this.decks.filter((d) => d.collection === collection);
  }
}
