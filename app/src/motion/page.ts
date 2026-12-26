// SPDX-License-Identifier: AGPL-3.0-or-later
// How pages come and go, as in the prototype. On the phone a page slides in
// from the right over the one beneath, which drifts a little left and dims,
// and leaves the same way. On the desktop the new page rises into place.
// Transforms and opacity only.
import { DURATION, SPRING_EASING, whenOver } from "./spring";

/** Where the page beneath rests while another is over it. */
const BENEATH: Keyframe = { transform: "translateX(-24%)", opacity: 0.6 };
const IN_PLACE: Keyframe = { transform: "none", opacity: 1 };
const OFF_RIGHT: Keyframe = { transform: "translateX(100%)" };

/** The desktop's rise: short, and eased out. */
const RISE: KeyframeAnimationOptions = { duration: 170, easing: "ease-out" };

/**
 * A page moves with the spring, holding its last frame until it is let go;
 * `done` runs once then. Left to end by itself, WebKit gives a press in the
 * slide's last moments to what is behind the page, and it does nothing.
 */
function glide(page: HTMLElement, frames: Keyframe[], done: () => void = () => undefined): Animation {
  const animation = page.animate(frames, { duration: DURATION, easing: SPRING_EASING, fill: "forwards" });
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

/** A page slides in from the right over the others. */
export function slideIn(page: HTMLElement): Animation {
  return glide(page, [OFF_RIGHT, { transform: "none" }]);
}

/** A page slides out to the right; `gone` runs once it is out of sight (or stopped). */
export function slideOut(page: HTMLElement, gone: () => void): Animation {
  const animation = page.animate([{ transform: "none" }, OFF_RIGHT], { duration: DURATION, easing: SPRING_EASING, fill: "forwards" });
  whenOver(animation, gone);
  return animation;
}

/** On the desktop, a page shown rises into place. */
export function rise(page: HTMLElement): Animation {
  return page.animate([{ opacity: 0, transform: "translateY(6px)" }, IN_PLACE], RISE);
}

/** The page beneath drifts left as another slides over it; `done` runs when it is out of sight. */
export function driftBeneath(page: HTMLElement, done: () => void): Animation {
  return glide(page, [IN_PLACE, BENEATH], done);
}

/** The page beneath comes back as the one over it leaves. */
export function returnFromBeneath(page: HTMLElement): Animation {
  return glide(page, [BENEATH, IN_PLACE]);
}
