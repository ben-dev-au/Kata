// SPDX-License-Identifier: AGPL-3.0-or-later
// Kata's one motion curve: the prototype's spring, soft but quick.

/** The longest any animation runs: motion never slows study. */
export const DURATION = 240;

/**
 * The spring's position from 0 to 1, sampled 60 times a second until it
 * settles (stiffness 210, damping 24, as in the prototype). It overshoots
 * by under 1%.
 */
export function springSamples(stiffness = 210, damping = 24): number[] {
  let x = 0;
  let v = 0;
  let t = 0;
  const step = 1 / 240;
  const out = [0];
  while (t < 3) {
    for (let i = 0; i < 4; i++) {
      v += (stiffness * (1 - x) - damping * v) * step;
      x += v * step;
      t += step;
    }
    out.push(x);
    if (t > 0.25 && Math.abs(1 - x) < 0.002 && Math.abs(v) < 0.01) {
      break;
    }
  }
  out[out.length - 1] = 1;
  return out;
}

const SAMPLES = springSamples();

/** The spring as a CSS easing, for the Web Animations API. */
export const SPRING_EASING = `linear(${SAMPLES.map((v) => v.toFixed(3)).join(",")})`;

/** The spring as a function of progress, for Svelte transitions. */
export function spring(progress: number): number {
  const at = Math.min(Math.max(progress, 0), 1) * (SAMPLES.length - 1);
  const i = Math.floor(at);
  const a = SAMPLES[i] ?? 1;
  const b = SAMPLES[i + 1] ?? 1;
  return a + (b - a) * (at - i);
}

/** How long past its length an animation may go unheard before it counts as over. */
const GRACE_MS = 120;

/**
 * Runs `then` once, when `animation` finishes or is cancelled, or once it
 * has had its length and a little more: a busy browser can drop either
 * event, and a close that waits on it would leave its layer on screen.
 */
export function whenOver(animation: Animation, then: () => void, ms: number = DURATION): void {
  let over = false;
  const end = () => {
    if (over) return;
    over = true;
    clearTimeout(timer);
    animation.removeEventListener("finish", end);
    animation.removeEventListener("cancel", end);
    then();
  };
  const timer = setTimeout(end, ms + GRACE_MS);
  animation.addEventListener("finish", end, { once: true });
  animation.addEventListener("cancel", end, { once: true });
}
