// SPDX-License-Identifier: AGPL-3.0-or-later
// Phone keyboards. Inside a code block they stop correcting, capitalising
// and suggesting, which only gets in the way of code; prose keeps them.
// The tool row rides on the keyboard by its inset from the layout's bottom.

import { EditorView } from "@codemirror/view";
import type { Extension } from "@codemirror/state";
import { blockAt } from "./code-blocks";

const PROSE = { autocorrect: "on", autocapitalize: "sentences", spellcheck: "true" };
const CODE = { autocorrect: "off", autocapitalize: "off", spellcheck: "false" };

/**
 * Room kept below the cursor for the phone's tool row, when it shows: as
 * much of the field's scroll area as the row (and the keyboard under it)
 * covers.
 */
export const roomForToolRow: Extension = EditorView.scrollMargins.of((view) => {
  const row = view.dom.ownerDocument.querySelector<HTMLElement>("[data-tool-row]");
  // Hidden on a wide screen, it is nowhere, which would measure as the very top.
  if (!row || row.getClientRects().length === 0) {
    return null;
  }
  let scroller = view.dom.parentElement;
  while (scroller && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) {
    scroller = scroller.parentElement;
  }
  const bottom = scroller ? scroller.getBoundingClientRect().bottom : window.innerHeight;
  return { bottom: Math.max(0, bottom - row.getBoundingClientRect().top) };
});

/** The field's typing aids, by where the cursor is. */
export const codeInput: Extension = EditorView.contentAttributes.of((view) => (blockAt(view.state)?.inCode ? CODE : PROSE));

/** How far the keyboard covers the layout's bottom, from the visible viewport. */
export function keyboardInset(layoutHeight: number, viewport: { height: number; offsetTop: number }): number {
  return Math.max(0, Math.round(layoutHeight - viewport.offsetTop - viewport.height));
}
