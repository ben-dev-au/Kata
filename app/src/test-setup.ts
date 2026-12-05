// SPDX-License-Identifier: AGPL-3.0-or-later
// jsdom has no media queries: every query reads as not matching, so the
// shell lays out as on a phone. Screens at each size are tested in
// Playwright.
if (typeof window.matchMedia !== "function") {
  Object.defineProperty(window, "matchMedia", {
    configurable: true,
    value: (media: string): MediaQueryList =>
      Object.assign(new EventTarget(), {
        matches: false,
        media,
        onchange: null,
        addListener: () => undefined,
        removeListener: () => undefined,
      }),
  });
}
