// SPDX-License-Identifier: AGPL-3.0-or-later
// What Archived and Recently deleted say about each thing kept
// (decisions 113, 117 and 122): what it holds, and when it was deleted and how
// long it stays.
import type { EntityRef } from "../core/api";

const n = (count: number) => count.toLocaleString("en-AU");
const plural = (count: number, one: string) => `${n(count)} ${one}${count === 1 ? "" : "s"}`;
const DAY_MS = 86_400_000;

/** What a deck, collection or card holds: "3 decks inside, 120 cards", "40 cards", "a card". */
export function holds(what: EntityRef, decks: number, cards: number): string {
  if (what.kind === "card") return "A card";
  // A deck counts itself; a collection doesn't.
  const inside = what.kind === "deck" ? decks - 1 : decks;
  const words = inside > 0 ? [`${plural(inside, "deck")} inside`, plural(cards, "card")] : [plural(cards, "card")];
  return words.join(", ").replace(/^./, (c) => c.toUpperCase());
}

/** Local midnight before `at`. */
function midnight(at: number): number {
  const d = new Date(at);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** When it was deleted, and how long Recently deleted keeps it: "Deleted today, kept 30 more days". */
export function deletedWhen(at: number, now: number, keptDays: number): string {
  const days = Math.max(0, Math.round((midnight(now) - midnight(at)) / DAY_MS));
  const when = days === 0 ? "today" : days === 1 ? "yesterday" : `${n(days)} days ago`;
  const left = Math.max(0, Math.ceil((at + keptDays * DAY_MS - now) / DAY_MS));
  return `Deleted ${when}, kept ${left === 1 ? "1 more day" : `${n(left)} more days`}`;
}
