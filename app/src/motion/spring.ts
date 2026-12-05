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
