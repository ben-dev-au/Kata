// SPDX-License-Identifier: AGPL-3.0-or-later
// When the sidebar fits, Settings' list beside its pages, and a deck's side
// beside its decks and cards: the desktop breakpoint and the room each needs,
// at the current root text size.

/** Below this window width, always tabs. */
export const BREAKPOINT_PX = 760;
/** The sidebar's width (`Shell.svelte`). */
export const SIDEBAR_REM = 15.625;
/** The narrowest page column worth showing beside it. */
export const PAGE_MIN_REM = 20;

/** Whether a window `width` px wide, with a root of `rootPx`, has room for the sidebar. */
export function roomForSidebar(width: number, rootPx: number): boolean {
  return width >= BREAKPOINT_PX && width >= (SIDEBAR_REM + PAGE_MIN_REM) * rootPx;
}

/** Settings' list and the gap after it (`StackPage.svelte`), and a page's own sides (`Shell.svelte`). */
export const TOPICS_REM = 13.5 + 2.25;
const PAGE_SIDES_REM = 2 * 2.75;
/** The narrowest column of settings worth showing beside their list. */
export const TOPIC_MIN_REM = 24;

/** Whether a window has room for Settings' list and a page beside it, after the sidebar. */
export function roomForTopics(width: number, rootPx: number): boolean {
  return roomForSidebar(width, rootPx) && width >= (SIDEBAR_REM + PAGE_SIDES_REM + TOPICS_REM + TOPIC_MIN_REM) * rootPx;
}

/** A deck's side and the gap before it (`Deck.svelte`). */
export const SIDE_REM = 18 + 2;
/** The narrowest column of decks and cards worth showing beside it. */
export const DECK_MIN_REM = 22;

/** Whether a window has room for a deck's side beside its decks and cards, after the sidebar. */
export function roomForSide(width: number, rootPx: number): boolean {
  return roomForSidebar(width, rootPx) && width >= (SIDEBAR_REM + PAGE_SIDES_REM + SIDE_REM + DECK_MIN_REM) * rootPx;
}
