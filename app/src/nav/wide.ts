// SPDX-License-Identifier: AGPL-3.0-or-later
// When the sidebar fits: the desktop breakpoint, and room beside the sidebar
// for a page, both at the current root text size.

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
