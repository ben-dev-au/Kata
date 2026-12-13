// SPDX-License-Identifier: AGPL-3.0-or-later
// How Home shows decks on this device: the main number (cards or minutes,
// decision 128) and the sort (decision 120). Read once at start; each change
// is kept at once.
import { readSetting, writeSetting } from "../settings/stored";
import { MAIN_NUMBER_KEY, readMain, type MainNumber } from "./card";
import { readSort, writeSort, type SortChoice } from "./sort";

export const SORT_KEY = "kata.home.sort";

export class HomeView {
  #main = $state<MainNumber>("cards");
  #sort = $state<SortChoice>(readSort(null));
  readonly #storage: Storage | undefined;

  constructor(storage?: Storage) {
    this.#storage = storage;
    this.#main = readMain(readSetting(MAIN_NUMBER_KEY, storage));
    this.#sort = readSort(readSetting(SORT_KEY, storage));
  }

  get main(): MainNumber {
    return this.#main;
  }

  set main(value: MainNumber) {
    this.#main = value;
    writeSetting(MAIN_NUMBER_KEY, value, this.#storage);
  }

  get sort(): SortChoice {
    return this.#sort;
  }

  set sort(value: SortChoice) {
    this.#sort = value;
    writeSetting(SORT_KEY, writeSort(value), this.#storage);
  }
}
