// SPDX-License-Identifier: AGPL-3.0-or-later
// What a list of cards can be sorted by (decision 177), kept on this device
// for every list.
import type { CardSort, CardSortKey } from "../core/api";
import type { IconName } from "../nav/Icon.svelte";

/** `order` is the library's own: deck by deck, each deck's oldest card first. */
export type OrderKey = "order" | CardSortKey;

export interface CardOrder {
  readonly key: OrderKey;
  readonly way: "usual" | "reversed";
}

interface OrderInfo {
  label: string;
  icon: IconName;
  /** The least first in its usual way round. */
  rising: boolean;
  /** Its usual way round in words, then the other; none for one with a single way. */
  ways: readonly [string, string] | null;
}

export const CARD_ORDERS: Readonly<Record<OrderKey, OrderInfo>> = {
  order: { label: "Deck order", icon: "stack", rising: true, ways: null },
  due: { label: "Due date", icon: "date", rising: true, ways: ["Soonest first", "Latest first"] },
  studied: { label: "Last studied", icon: "date", rising: false, ways: ["Newest first", "Oldest first"] },
  added: { label: "Date added", icon: "date", rising: true, ways: ["Oldest first", "Newest first"] },
  known: { label: "How well known", icon: "share", rising: true, ways: ["Least first", "Most first"] },
  question: { label: "Question", icon: "text", rising: true, ways: ["A to Z", "Z to A"] },
};

export const DECK_ORDER: CardOrder = { key: "order", way: "usual" };

/** Whether the least comes first. */
export function risingNow({ key, way }: CardOrder): boolean {
  return CARD_ORDERS[key].rising === (way === "usual");
}

/** What `order` asks the core for; `null` for the library's own order. */
export function askedSort(order: CardOrder): CardSort | null {
  return order.key === "order" ? null : { key: order.key, reversed: !risingNow(order) };
}

/** What the sort bar says: in one deck alone, deck order is when each card was added. */
export function shownSort(order: CardOrder, spansDecks: boolean): CardOrder {
  return order.key === "order" && !spansDecks ? { key: "added", way: "usual" } : order;
}

/** `order` the other way round. */
export function turned({ key, way }: CardOrder): CardOrder {
  return { key, way: way === "usual" ? "reversed" : "usual" };
}

/** A choice kept as text ("due", "studied reversed"), or deck order for anything else. */
export function readCardSort(text: string | null): CardOrder {
  const [key = "", way] = (text ?? "").split(" ");
  if (!Object.hasOwn(CARD_ORDERS, key) || key === "order") return DECK_ORDER;
  return { key: key as OrderKey, way: way === "reversed" ? "reversed" : "usual" };
}

export function writeCardSort({ key, way }: CardOrder): string {
  return way === "usual" ? key : `${key} reversed`;
}
