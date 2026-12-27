// SPDX-License-Identifier: AGPL-3.0-or-later
// Where a phone's tools sit: above the keyboard, or above the tabs when
// there is none on screen (a hardware keyboard).
import { onMount } from "svelte";
import { keyboardInset } from "./phone-input";

/** Called as a component is made: how far up from the window's bottom its tools go, kept current. */
export function aboveKeyboard(): { readonly inset: number } {
  let inset = $state(0);
  onMount(() => {
    const viewport = window.visualViewport;
    if (!viewport) {
      return;
    }
    const follow = () => {
      const tabs = document.querySelector<HTMLElement>("[data-tabs]");
      const below = tabs ? window.innerHeight - tabs.getBoundingClientRect().top : 0;
      inset = Math.max(keyboardInset(window.innerHeight, viewport), below);
    };
    follow();
    viewport.addEventListener("resize", follow);
    viewport.addEventListener("scroll", follow);
    return () => {
      viewport.removeEventListener("resize", follow);
      viewport.removeEventListener("scroll", follow);
    };
  });
  return {
    get inset() {
      return inset;
    },
  };
}
