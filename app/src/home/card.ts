// SPDX-License-Identifier: AGPL-3.0-or-later
// What a deck card says: its main number (cards or minutes, decision 128),
// when a resting deck comes round again, and the words a screen reader hears.
import { PER_MINUTE } from "./ready";
import type { Totals } from "./totals";

export type MainNumber = "cards" | "minutes";

/** The setting's key on this device, and its default. */
export const MAIN_NUMBER_KEY = "kata.home.main-number";
export const DEFAULT_MAIN: MainNumber = "cards";

export function readMain(text: string | null): MainNumber {
  return text === "minutes" ? "minutes" : DEFAULT_MAIN;
}

/** Today's part: the cards left, or about how many minutes they take (prompts, three a minute; 1 at least while any are left). */
export function mainNumber(totals: Totals, main: MainNumber): number {
  const cards = totals.dueCards + totals.fresh;
  if (main === "cards" || cards === 0) return cards;
  return Math.max(1, Math.round((totals.due + totals.fresh) / PER_MINUTE));
}

const DAY_MS = 86_400_000;

/** A local day (days since 1970) as `YYYY-MM-DD`, to set beside learn-by dates. */
export function dayText(day: number): string {
  return new Date(day * DAY_MS).toISOString().slice(0, 10);
}

/** Local midnight before `at`. */
function midnight(at: number): number {
  const d = new Date(at);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** When a deck comes round again, said by day: "tomorrow", a weekday within the week, else the date ("14 Jan"). */
export function comesRound(due: number, now: number): string {
  const days = Math.round((midnight(due) - midnight(now)) / DAY_MS);
  const when = new Date(due);
  if (days <= 0) return "later today";
  if (days === 1) return "tomorrow";
  if (days < 7) return when.toLocaleDateString("en-AU", { weekday: "short" });
  return when.toLocaleDateString("en-AU", { day: "numeric", month: "short" });
}

const n = (count: number) => count.toLocaleString("en-AU");
const plural = (count: number, one: string, many = `${one}s`) => `${n(count)} ${count === 1 ? one : many}`;

/** The whole card in words, for a screen reader: what the marks say. */
export function cardWords(name: string, totals: Totals, inside: number, again: string | null): string {
  const left = totals.dueCards + totals.fresh;
  const minutes = mainNumber(totals, "minutes");
  let day = "";
  if (left > 0) {
    day = `${n(totals.dueCards)} due${totals.fresh > 0 ? ` and ${n(totals.fresh)} new` : ""}, about ${n(minutes)} min${totals.reviewedToday > 0 ? `, ${n(totals.reviewedToday)} done today` : ""}`;
  } else if (totals.reviewedToday > 0) {
    day = `done today${again === null ? "" : `, next review ${again}`}`;
  } else if (totals.total > 0) {
    day = `resting${again === null ? "" : `, next review ${again}`}`;
  }
  const progress = totals.total > 0 ? `${n(totals.mastered)} of ${n(totals.total)} mastered, ${n(totals.learning)} learning` : "no cards yet";
  const by = totals.learnBy === null ? "" : `learn by ${new Date(`${totals.learnBy}T00:00`).toLocaleDateString("en-AU", { day: "numeric", month: "long" })}`;
  return [name, inside > 0 ? `${plural(inside, "deck")} inside` : "", day, progress, by].filter((part) => part !== "").join(", ");
}
