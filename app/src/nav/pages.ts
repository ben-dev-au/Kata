// SPDX-License-Identifier: AGPL-3.0-or-later
// Which screen draws each page in the stack: the four places, which take
// nothing, and the pages they open, which take what to show.
import type { Component } from "svelte";
import Archived from "../pages/Archived.svelte";
import Browse from "../pages/Browse.svelte";
import Card from "../pages/Card.svelte";
import Collection from "../pages/Collection.svelte";
import Connections from "../pages/Connections.svelte";
import Deck from "../pages/Deck.svelte";
import Deleted from "../pages/Deleted.svelte";
import DeckSettings from "../pages/DeckSettings.svelte";
import Editor from "../pages/Editor.svelte";
import Home from "../pages/Home.svelte";
import Import from "../import/Import.svelte";
import Stats from "../pages/Stats.svelte";
import SyncBackups from "../pages/SyncBackups.svelte";
import You from "../pages/You.svelte";
import type { PageName, Params, Place } from "./router.svelte";

export type Opened = Exclude<PageName, Place>;

export const PLACE_PAGES: Record<Place, Component> = { home: Home, browse: Browse, stats: Stats, you: You };

/** Each opened page gets its params and the key of the router entry it was opened as. */
export const OPENED_PAGES: Record<Opened, Component<{ params: Params; entryKey: number }>> = {
  deck: Deck,
  collection: Collection,
  "deck-settings": DeckSettings,
  card: Card,
  editor: Editor,
  archived: Archived,
  deleted: Deleted,
  import: Import,
  connections: Connections,
  sync: SyncBackups,
};

export function isOpened(page: PageName): page is Opened {
  return Object.hasOwn(OPENED_PAGES, page);
}
