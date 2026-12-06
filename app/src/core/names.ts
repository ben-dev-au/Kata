// SPDX-License-Identifier: AGPL-3.0-or-later
// The rule for a name the user types for a deck or collection, as the core
// checks it, so a form can say what is wrong before sending.
import { MAX_NAME, type NameProblem } from "./api";

// Control characters, and those that reorder the text around them
// (bidirectional embeddings, overrides and isolates).
const REFUSED = /[\p{Cc}\u202A-\u202E\u2066-\u2069]/u;

/** What is wrong with `text` as a name, once trimmed; `null` if nothing. */
export function nameProblem(text: string): NameProblem | null {
  const name = text.trim();
  if (name === "") {
    return "empty";
  }
  if (REFUSED.test(name)) {
    return "control";
  }
  return [...name].length > MAX_NAME ? "long" : null;
}
