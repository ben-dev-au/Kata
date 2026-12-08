// SPDX-License-Identifier: AGPL-3.0-or-later
// A field's size near its limit (decision 11): the meter shows from 200 KB.
import { MAX_FIELD_BYTES } from "../core/api";

export const METER_FROM = 200 * 1024;
const KB = 1024;

export function meterShows(bytes: number): boolean {
  return bytes >= METER_FROM;
}

/** "212 KB of 256 KB". */
export function sizeWords(bytes: number): string {
  return `${String(Math.round(bytes / KB))} KB of ${String(MAX_FIELD_BYTES / KB)} KB`;
}
