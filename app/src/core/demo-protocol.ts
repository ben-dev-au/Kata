// SPDX-License-Identifier: AGPL-3.0-or-later
// What the web demo's page and its worker say to each other.

export interface Request {
  id: number;
  command: string;
  args: Record<string, unknown> | undefined;
}

export type Reply = { id: number; ok: unknown } | { id: number; error: unknown };

/** Asks the worker to empty the library and load the sample decks again; not one of the core's commands. */
export const START_AGAIN = "start_again";
