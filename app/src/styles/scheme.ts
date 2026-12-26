// SPDX-License-Identifier: AGPL-3.0-or-later
// Kata's own light or dark setting, over the system's, kept on this device.
import { readSetting, writeSetting } from "../settings/stored";

export type Scheme = "system" | "light" | "dark";

/** The choices, in words. */
export const SCHEMES: readonly (readonly [Scheme, string])[] = [
  ["system", "Match system"],
  ["light", "Light"],
  ["dark", "Dark"],
];

const KEY = "kata.scheme";

/** Follow the system, or hold to light or dark. */
export function applyScheme(scheme: Scheme, root: HTMLElement = document.documentElement): void {
  if (scheme === "system") {
    delete root.dataset["scheme"];
  } else {
    root.dataset["scheme"] = scheme;
  }
}

/** The setting in use, saved or not: storage may refuse it. */
export function appliedScheme(root: HTMLElement = document.documentElement): Scheme {
  const value = root.dataset["scheme"];
  return value === "light" || value === "dark" ? value : "system";
}

/** The setting saved on this device; the system's when none is. */
export function savedScheme(): Scheme {
  const value = readSetting(KEY);
  return value === "light" || value === "dark" ? value : "system";
}

export function saveScheme(scheme: Scheme): void {
  writeSetting(KEY, scheme === "system" ? null : scheme);
}
