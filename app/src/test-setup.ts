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

// jsdom has no layout, so nothing is ever resized: an observer that never
// reports. Sizes are tested in Playwright.
if (typeof window.ResizeObserver !== "function") {
  class StillObserver {
    observe(): void {}
    unobserve(): void {}
    disconnect(): void {}
  }
  Object.defineProperty(window, "ResizeObserver", { configurable: true, value: StillObserver });
}

// jsdom has no layout, so a text range has no boxes: empty ones, for the
// card editor (CodeMirror measures ranges). Layout is tested in Playwright.
if (typeof Range.prototype.getClientRects !== "function") {
  const none = (): DOMRectList => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Object.defineProperty(Range.prototype, "getClientRects", { configurable: true, value: none });
  Object.defineProperty(Range.prototype, "getBoundingClientRect", { configurable: true, value: () => new DOMRect() });
}
