// SPDX-License-Identifier: AGPL-3.0-or-later
// A graded card leaves: Good (or Hard, or Easy) flies off to the right;
// Again tucks under the pile, to come back. A copy moves, so the next card
// is already in place and answerable while it goes. Transforms and opacity
// only, within the 240 ms every motion keeps to.
import type { Grade } from "../core/api";
import { DURATION } from "../motion/spring";

/** Send a copy of `card` off from where it is drawn, inside `stage`. */
export function flyAway(card: HTMLElement, stage: HTMLElement, grade: Grade): void {
  const copy = card.cloneNode(true) as HTMLElement;
  const at = card.getBoundingClientRect();
  const box = stage.getBoundingClientRect();
  copy.removeAttribute("data-review-card");
  copy.setAttribute("aria-hidden", "true");
  copy.inert = true;
  copy.classList.add("fly");
  const from = card.style.transform || "none";
  Object.assign(copy.style, {
    position: "absolute",
    left: `${String(at.left - box.left)}px`,
    top: `${String(at.top - box.top)}px`,
    width: `${String(at.width)}px`,
    height: `${String(at.height)}px`,
    margin: "0",
    maxHeight: "none",
    pointerEvents: "none",
    transform: from,
  });
  stage.append(copy);
  const moves =
    grade === "again"
      ? copy.animate(
          [
            { transform: from, zIndex: 4, opacity: 1 },
            { transform: "translateX(-46%) rotate(-6deg)", zIndex: 4, opacity: 1, offset: 0.4 },
            { transform: "translateX(-46%) rotate(-6deg)", zIndex: 0, opacity: 1, offset: 0.41 },
            { transform: "translate(-4%, 18px) scale(0.94)", zIndex: 0, opacity: 0 },
          ],
          { duration: DURATION, easing: "ease-in-out", fill: "forwards" },
        )
      : copy.animate(
          [
            { transform: from, opacity: 1 },
            { transform: "translateX(115%) rotate(10deg)", opacity: 0 },
          ],
          { duration: 220, easing: "cubic-bezier(.3,.6,.4,1)", fill: "forwards" },
        );
  const done = () => copy.remove();
  moves.addEventListener("finish", done, { once: true });
  moves.addEventListener("cancel", done, { once: true });
}
