// SPDX-License-Identifier: AGPL-3.0-or-later
// What is said in place of cards while answers given can't be saved yet:
// reading on would offer them again, so they are saved first.

export const SAVING_FIRST = "Saving your last answers first.";

/** How many answers wait, in words. */
export function notSavedYet(answers: number): string {
  return answers === 1 ? "1 answer isn't saved yet." : `${answers.toLocaleString("en-AU")} answers aren't saved yet.`;
}
