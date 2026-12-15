// SPDX-License-Identifier: AGPL-3.0-or-later
// What every screen reaches: the page stack, the library, and the settings.
import { getContext, setContext } from "svelte";
import type { EditorSettings } from "../editor/settings.svelte";
import type { HomeView } from "../home/view.svelte";
import type { Motion } from "../motion/motion.svelte";
import type { StudySettings } from "../review/settings.svelte";
import type { BrowseFilter } from "./browse-filter.svelte";
import type { Library } from "./library.svelte";
import type { ReviewLayer } from "./review.svelte";
import type { Router } from "./router.svelte";

export interface AppContext {
  readonly router: Router;
  readonly library: Library;
  readonly motion: Motion;
  readonly review: ReviewLayer;
  readonly browse: BrowseFilter;
  readonly study: StudySettings;
  readonly editor: EditorSettings;
  readonly home: HomeView;
}

const KEY = Symbol("kata");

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
