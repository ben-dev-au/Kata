// SPDX-License-Identifier: AGPL-3.0-or-later
// Which practice modes a deck can't open, and why, in one plain line each,
// so a mode never opens on nothing.
import type { CoreApi, StudyMode } from "../core/api";

export const NO_SHORT_ANSWERS = "No cards with short answers yet.";
export const FOUR_ANSWERS = "Needs 4 different answers.";
export const ALL_SUSPENDED = "Every card is suspended.";

export type Reasons = Partial<Record<StudyMode, string>>;

/** Why each practice mode can't open on `deck`; a mode it suits has no entry. */
export async function whyNot(core: CoreApi, deck: string, dayStart: number): Promise<Reasons> {
  const asks = async (mode: StudyMode) => (await core.study({ scope: { kind: "deck", deck }, mode, dayStart, cards: 1 }, null, 1)).prompts.length > 0;
  const [typed, choice, match] = await Promise.all([asks("typed"), asks("multiple_choice"), asks("match")]);
  const reasons: Reasons = {};
  if (!typed) {
    reasons.typed = NO_SHORT_ANSWERS;
  }
  if (!choice) {
    // Short answers, but too few different ones to make four options.
    reasons.multiple_choice = typed ? FOUR_ANSWERS : NO_SHORT_ANSWERS;
  }
  if (!match) {
    reasons.match = NO_SHORT_ANSWERS;
  }
  return reasons;
}
