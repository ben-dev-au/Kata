// SPDX-License-Identifier: AGPL-3.0-or-later
// Kata's own light or dark setting, over the system's.

export type Scheme = "system" | "light" | "dark";

/** Follow the system, or hold to light or dark. */
export function applyScheme(scheme: Scheme, root: HTMLElement = document.documentElement): void {
  if (scheme === "system") {
    delete root.dataset["scheme"];
  } else {
    root.dataset["scheme"] = scheme;
  }
}
