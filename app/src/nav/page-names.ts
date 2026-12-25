// SPDX-License-Identifier: AGPL-3.0-or-later
// What a page is called where another names it: Back says where it goes.
import type { Entry, PageName } from "./router.svelte";
import { isSettingsPage, settingsLabel, type SettingsPageName } from "./settings-pages";

/** Decks in no collection, wherever a collection would be named (decision 175). */
export const NO_COLLECTION = "Not in a collection";

const NAMES: Record<Exclude<PageName, SettingsPageName>, string> = {
  home: "Home",
  browse: "Browse",
  stats: "Stats",
  settings: "Settings",
  deck: "Deck",
  collection: "Collection",
  "deck-settings": "Deck settings",
  card: "Card",
  editor: "New card",
};

interface Named {
  deck(id: string): { name: string } | undefined;
  collection(id: string): { name: string } | undefined;
}

export function nameOf({ page, params }: Pick<Entry, "page" | "params">, library: Named): string {
  const id = params["id"];
  if (isSettingsPage(page)) return settingsLabel(page);
  if (page === "editor" && id !== undefined) return "Edit card";
  if (page === "collection" && id === "none") return NO_COLLECTION;
  const own = id === undefined ? undefined : page === "deck" ? library.deck(id)?.name : page === "collection" ? library.collection(id)?.name : undefined;
  return own ?? NAMES[page];
}
