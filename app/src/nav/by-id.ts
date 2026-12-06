// SPDX-License-Identifier: AGPL-3.0-or-later

/** Look items up by id. Built afresh when the list changes, never changed in place. */
export function byId<T extends { readonly id: string }>(items: readonly T[]): ReadonlyMap<string, T> {
  return new Map(items.map((item) => [item.id, item]));
}
