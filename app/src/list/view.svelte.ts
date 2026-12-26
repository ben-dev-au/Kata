// SPDX-License-Identifier: AGPL-3.0-or-later
// How lists of cards show on this device, the same for every deck and for
// Browse: their order and their columns. Read once at start; each change is
// kept at once.
import { readSetting, writeSetting } from "../settings/stored";
import { readColumns, writeColumns, type CardColumn } from "./card-columns";
import { readCardSort, writeCardSort, type CardOrder } from "./card-sort";

export const CARD_SORT_KEY = "kata.cards.sort";
export const CARD_COLUMNS_KEY = "kata.cards.columns";

export class CardListView {
  #sort = $state.raw<CardOrder>(readCardSort(null));
  #columns = $state.raw<readonly CardColumn[]>(readColumns(null));
  readonly #storage: Storage | undefined;

  constructor(storage?: Storage) {
    this.#storage = storage;
    this.#sort = readCardSort(readSetting(CARD_SORT_KEY, storage));
    this.#columns = readColumns(readSetting(CARD_COLUMNS_KEY, storage));
  }

  get sort(): CardOrder {
    return this.#sort;
  }

  set sort(value: CardOrder) {
    this.#sort = value;
    writeSetting(CARD_SORT_KEY, writeCardSort(value), this.#storage);
  }

  get columns(): readonly CardColumn[] {
    return this.#columns;
  }

  set columns(value: readonly CardColumn[]) {
    this.#columns = value;
    writeSetting(CARD_COLUMNS_KEY, writeColumns(value), this.#storage);
  }
}
