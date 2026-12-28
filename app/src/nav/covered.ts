// SPDX-License-Identifier: AGPL-3.0-or-later
import type { ReviewLayer } from "./review.svelte";

/** Whether a review or a question is over the page: another question would open on top of it. */
export function covered(review: ReviewLayer): boolean {
  return review.isOpen || document.querySelector("dialog[open]") !== null;
}
