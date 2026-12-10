// SPDX-License-Identifier: AGPL-3.0-or-later
// What is said in place of cards while answers given can't be saved yet:
// reading on would offer them again, so they are saved first.
import type { Waiting } from "../core/api";

export const SAVING_FIRST = "Saving your last answers first.";

/** How many answers wait, in words, and why when another copy of Kata holds the library. */
export function notSavedYet({ answers, elsewhere }: Waiting): string {
  const count = answers === 1 ? "1 answer isn't saved yet." : `${answers.toLocaleString("en-AU")} answers aren't saved yet.`;
  return elsewhere ? `${count} Another copy of Kata has this library open: close it, then try again.` : count;
}
