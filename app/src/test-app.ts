// SPDX-License-Identifier: AGPL-3.0-or-later
// The whole app mounted over a made-up library, for tests that move between
// its pages. jsdom draws no animations, so these ask for reduced motion and
// pages come and go at once.
import { mount, unmount } from "svelte";
import { afterAll, beforeAll, expect, vi } from "vitest";
import App from "./App.svelte";
import type { FakeCore } from "./core/fake";

/** Ask for reduced motion while this file's tests run. */
export function reduceMotion(): void {
  const matchMedia = window.matchMedia.bind(window);
  beforeAll(() => {
    const reduced = (media: string) => Object.assign(matchMedia(media), { matches: media.includes("reduce") });
    Object.defineProperty(window, "matchMedia", { configurable: true, value: reduced });
    Object.defineProperty(Document.prototype, "getAnimations", { configurable: true, value: () => [] });
  });
  afterAll(() => {
    Object.defineProperty(window, "matchMedia", { configurable: true, value: matchMedia });
    Reflect.deleteProperty(Document.prototype, "getAnimations");
  });
}

export interface Mounted {
  target: HTMLElement;
  /** The page on top. */
  top(): HTMLElement;
  /** The button in `within` whose words are `text`. */
  button(within: HTMLElement, text: string): HTMLButtonElement;
  /** Press the page's way back, whatever it is named after. */
  back(): void;
  close(): void;
}

/** The app over `core`, once Home shows its decks. */
export async function mountApp(core: FakeCore): Promise<Mounted> {
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(App, { target, props: { core } });
  await vi.waitFor(() => expect(target.querySelector("[data-page=home] [data-ready]")).not.toBeNull());
  return {
    target,
    top() {
      const page = target.querySelector<HTMLElement>("[data-top]");
      if (!page) throw new Error("no page on top");
      return page;
    },
    button(within, text) {
      const found = [...within.querySelectorAll("button")].find((b) => b.textContent.trim() === text);
      if (!found) throw new Error(`no ${text} button`);
      return found;
    },
    back() {
      const way = target.querySelector<HTMLElement>("[data-top] button[aria-label^='Back to ']");
      if (!way) throw new Error("no way back");
      way.click();
    },
    close() {
      void unmount(app);
      target.remove();
    },
  };
}
