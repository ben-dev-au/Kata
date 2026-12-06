// SPDX-License-Identifier: AGPL-3.0-or-later
// How pages come and go, as in the prototype. On the phone a page slides in
// from the right over the one beneath, which drifts a little left and dims,
// and leaves the same way. On the desktop the new page rises into place.
// Transforms and opacity only.
import { DURATION, SPRING_EASING } from "./spring";

/** Where the page beneath rests while another is over it. */
const BENEATH: Keyframe = { transform: "translateX(-24%)", opacity: 0.6 };
const IN_PLACE: Keyframe = { transform: "none", opacity: 1 };
const OFF_RIGHT: Keyframe = { transform: "translateX(100%)" };

/** The desktop's rise: short, and eased out. */
const RISE: KeyframeAnimationOptions = { duration: 170, easing: "ease-out" };

/** A page slides in from the right over the others. */
export function slideIn(page: HTMLElement): Animation {
  return page.animate([OFF_RIGHT, { transform: "none" }], { duration: DURATION, easing: SPRING_EASING });
}

/** A page slides out to the right; `gone` runs once it is out of sight (or stopped). */
export function slideOut(page: HTMLElement, gone: () => void): Animation {
  const animation = page.animate([{ transform: "none" }, OFF_RIGHT], { duration: DURATION, easing: SPRING_EASING, fill: "forwards" });
  animation.addEventListener("finish", gone, { once: true });
  animation.addEventListener("cancel", gone, { once: true });
  return animation;
}

/** On the desktop, a page shown rises into place. */
export function rise(page: HTMLElement): Animation {
  return page.animate([{ opacity: 0, transform: "translateY(6px)" }, IN_PLACE], RISE);
}

/** The page beneath drifts left as another slides over it; `done` runs when it is out of sight. */
export function driftBeneath(page: HTMLElement, done: () => void): Animation {
  const animation = page.animate([IN_PLACE, BENEATH], { duration: DURATION, easing: SPRING_EASING, fill: "forwards" });
  // Cancelling a finished animation fires its cancel event too, so stop
  // listening for it first: `done` runs once either way.
  const end = () => {
    animation.removeEventListener("cancel", done);
    animation.cancel();
    done();
  };
  animation.addEventListener("finish", end, { once: true });
  animation.addEventListener("cancel", done, { once: true });
  return animation;
}

/** The page beneath comes back as the one over it leaves. */
export function returnFromBeneath(page: HTMLElement): Animation {
  return page.animate([BENEATH, IN_PLACE], { duration: DURATION, easing: SPRING_EASING });
}
