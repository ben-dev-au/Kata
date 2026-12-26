// SPDX-License-Identifier: AGPL-3.0-or-later
// Which screen draws each page in the stack: the places and Settings' pages,
// which take nothing, and the rest, which take what to show.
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
import Settings from "../pages/Settings.svelte";
import About from "../settings/About.svelte";
import Appearance from "../settings/Appearance.svelte";
import DailyTime from "../settings/DailyTime.svelte";
import EditorSettings from "../settings/EditorSettings.svelte";
import StudySessions from "../settings/StudySessions.svelte";
import type { PageName, Params, Place } from "./router.svelte";
import type { SettingsPageName } from "./settings-pages";

export type Opened = Exclude<PageName, Place | SettingsPageName>;

/** The places and Settings' pages: each shows itself, and is told nothing. */
export const PLAIN_PAGES: Record<Place | SettingsPageName, Component> = {
  home: Home,
  browse: Browse,
  stats: Stats,
  settings: Settings,
  "daily-time": DailyTime,
  "study-sessions": StudySessions,
  "editor-settings": EditorSettings,
  appearance: Appearance,
  sync: SyncBackups,
  connections: Connections,
  about: About,
  import: Import,
  archived: Archived,
  deleted: Deleted,
};

/** Each opened page gets its params and the key of the router entry it was opened as. */
export const OPENED_PAGES: Record<Opened, Component<{ params: Params; entryKey: number }>> = {
  deck: Deck,
  collection: Collection,
  "deck-settings": DeckSettings,
  card: Card,
  editor: Editor,
};

export function isOpened(page: PageName): page is Opened {
  return Object.hasOwn(OPENED_PAGES, page);
}
