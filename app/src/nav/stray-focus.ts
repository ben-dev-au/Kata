// SPDX-License-Identifier: AGPL-3.0-or-later
// Focus left with a control that went away falls to the page's body, where a
// keyboard or screen reader user would have to start again from the top.

/** The title of the page on top, which takes focus when nothing else on the page should. */
export function pageTitle(): HTMLElement | null {
  return document.querySelector<HTMLElement>("[data-top] h1");
}

/** Put focus on `to` if it fell to the body; focus put somewhere since is left there. */
export function focusIfLost(to: HTMLElement | null | undefined): void {
  const active = document.activeElement;
  if (active === null || active === document.body) {
    to?.focus({ preventScroll: true });
  }
}
