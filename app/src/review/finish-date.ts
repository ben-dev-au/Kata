// SPDX-License-Identifier: AGPL-3.0-or-later
// The date the Done stamp shows, chosen from what is known of the finish.
// The stamp waits, unseen, until one is known, so its text never changes
// once it shows.

/** What is known of the day a session finished on, each as days since 1970, or `null` while unknown. */
export interface Finish {
  /** The library's date at the finish, when its day still held then (no midnight or zone change since it was read). */
  held: number | null;
  /** The session's own date for the finish, as the core counted it; `null` until read, or when that read failed. */
  session: number | null;
  /** Whether the session's finish has settled: its own date read, or that read failed. */
  settled: boolean;
  /** The date of a day the library was asked for after the finish. */
  readSince: number | null;
}

/**
 * The library's date when its day held at the finish, which is the core's
 * date for it and known at once; otherwise the session's own; otherwise,
 * only once the session's finish has settled without it, a day the library
 * was asked for after the finish.
 */
export function stampDate(finish: Finish): number | null {
  return finish.held ?? finish.session ?? (finish.settled ? finish.readSince : null);
}

/** `date`, the library's, when its day was asked for at `askedAt`, at or after `finishedAt`; otherwise `null`. */
export function readSince(finishedAt: number | null, askedAt: number, date: number | null): number | null {
  return finishedAt !== null && askedAt >= finishedAt ? date : null;
}
