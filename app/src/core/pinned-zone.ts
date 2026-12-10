// SPDX-License-Identifier: AGPL-3.0-or-later
// For tests: the device's time zone, set by the test rather than by the
// machine running it, so a day's edges are the same everywhere.
import { vi } from "vitest";

let pinned = "UTC";

/**
 * Make the device say it is in `zone` (any name, known or not) until the
 * test's mocks are restored; called again, it moves the device there.
 */
export function pinDeviceZone(zone: string): void {
  const resolved = Intl.DateTimeFormat.prototype.resolvedOptions;
  if (!vi.isMockFunction(resolved)) {
    vi.spyOn(Intl.DateTimeFormat.prototype, "resolvedOptions").mockImplementation(function (this: Intl.DateTimeFormat) {
      return { ...resolved.call(this), timeZone: pinned };
    });
  }
  pinned = zone;
}

/** The date `y-m-d` as days since 1970-01-01. */
export function daysSince1970(y: number, m: number, d: number): number {
  return Date.UTC(y, m - 1, d) / 86_400_000;
}
