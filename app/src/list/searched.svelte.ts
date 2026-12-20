// SPDX-License-Identifier: AGPL-3.0-or-later
// The text a list is searched by: what is typed, once typing pauses.
import { MAX_SEARCH } from "../core/api";

/** Quiet after typing before searching, so each key isn't a search. */
const QUIET_MS = 120;

/** `typed`, trailing it by the quiet time. Made as a component starts. */
export function searchedText(typed: () => string): { readonly text: string } {
  const now = () => typed().slice(0, MAX_SEARCH);
  let text = $state(now());
  $effect(() => {
    const next = now();
    if (next === text) return;
    const timer = setTimeout(() => (text = next), QUIET_MS);
    return () => {
      clearTimeout(timer);
    };
  });
  return {
    get text() {
      return text;
    },
  };
}
