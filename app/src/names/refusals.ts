// SPDX-License-Identifier: AGPL-3.0-or-later
// Why the core refused a name, in one plain line.
import { CoreError, MAX_NAME, type NameProblem } from "../core/api";

const SAYS: Record<NameProblem, string> = {
  empty: "Give it a name.",
  long: `Keep the name to ${String(MAX_NAME)} characters or fewer.`,
  control: "Names can't hold tabs, line breaks or hidden marks.",
};

/** What to say of a name with that wrong with it. */
export const says = (problem: NameProblem): string => SAYS[problem];

/** What `error` says is wrong with a name, if that is what it's about. */
export function nameRefused(error: unknown): string | null {
  return error instanceof CoreError && error.detail.kind === "badName" ? says(error.detail.reason) : null;
}
