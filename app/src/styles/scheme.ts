// SPDX-License-Identifier: AGPL-3.0-or-later
// Kata's own light or dark setting, over the system's, kept on this device.

export type Scheme = "system" | "light" | "dark";

const KEY = "kata.scheme";

/** Follow the system, or hold to light or dark. */
export function applyScheme(scheme: Scheme, root: HTMLElement = document.documentElement): void {
  if (scheme === "system") {
    delete root.dataset["scheme"];
  } else {
    root.dataset["scheme"] = scheme;
  }
}

/** The setting saved on this device; the system's when none is, or it can't be read. */
export function savedScheme(storage: Storage | undefined = globalThis.localStorage): Scheme {
  try {
    const value = storage?.getItem(KEY);
    return value === "light" || value === "dark" ? value : "system";
  } catch {
    return "system";
  }
}

export function saveScheme(scheme: Scheme, storage: Storage | undefined = globalThis.localStorage): void {
  try {
    if (scheme === "system") {
      storage?.removeItem(KEY);
    } else {
      storage?.setItem(KEY, scheme);
    }
  } catch {
    // Private browsing or a full disk: the setting lasts until the app closes.
  }
}
