// SPDX-License-Identifier: AGPL-3.0-or-later
// What every screen reaches: the page stack, the library, and the settings.
import { getContext, setContext } from "svelte";
import type { EditorSettings } from "../editor/settings.svelte";
import type { HomeView } from "../home/view.svelte";
import type { Motion } from "../motion/motion.svelte";
import type { StudySettings } from "../review/settings.svelte";
import type { WorkloadSettings } from "../settings/workload.svelte";
import type { CardListView } from "../list/view.svelte";
import type { BrowseFilter } from "./browse-filter.svelte";
import type { Library } from "./library.svelte";
import type { ReviewLayer } from "./review.svelte";
import type { Entry, Router } from "./router.svelte";

export interface AppContext {
  readonly router: Router;
  readonly library: Library;
  readonly motion: Motion;
  readonly review: ReviewLayer;
  readonly browse: BrowseFilter;
  readonly study: StudySettings;
  readonly editor: EditorSettings;
  readonly home: HomeView;
  readonly workload: WorkloadSettings;
  /** How every list of cards is sorted, and its columns. */
  readonly cardLists: CardListView;
}

const KEY = Symbol("kata");
const PAGE = Symbol("page");

export function provideApp(app: AppContext): void {
  setContext(KEY, app);
}

/** The shell's context where there is one: a card shown outside the shell (a test) has none. */
export function appIfAny(): AppContext | undefined {
  return getContext<AppContext | undefined>(KEY);
}

export function useApp(): AppContext {
  const app = getContext<AppContext | undefined>(KEY);
  if (!app) {
    throw new Error("a screen outside the shell");
  }
  return app;
}

/** The page a screen is drawn as. */
export interface PageContext {
  readonly entry: Entry;
  /** Drawn beside Settings' list, which has the way back. */
  readonly framed: boolean;
  /** On top of the stack, not drawn beneath the page that is. */
  readonly top: boolean;
  /** Go back from it, as its own Back does. */
  leave(): boolean;
}

export function providePage(page: PageContext): void {
  setContext(PAGE, page);
}

/** The page this is drawn in; none for a screen drawn on its own (a test). */
export function pageIfAny(): PageContext | undefined {
  return getContext<PageContext | undefined>(PAGE);
}
