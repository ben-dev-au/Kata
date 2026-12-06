// SPDX-License-Identifier: AGPL-3.0-or-later
// A worn-ink texture for stamps: a small mask of uneven opacity, made once
// at start-up and set as `--ink-mask` on the root.
import { seeded } from "./seeded";

const WIDTH = 140;
const HEIGHT = 48;

export function setInkMask(root: HTMLElement = document.documentElement): void {
  const canvas = document.createElement("canvas");
  canvas.width = WIDTH;
  canvas.height = HEIGHT;
  const context = canvas.getContext("2d");
  if (!context) {
    // Stamps show as solid ink.
    return;
  }
  const image = context.createImageData(WIDTH, HEIGHT);
  const random = seeded(7);
  for (let i = 0; i < WIDTH * HEIGHT; i += 1) {
    const x = i % WIDTH;
    const y = Math.floor(i / WIDTH);
    const blot = Math.sin(x * 0.21) * Math.cos(y * 0.37) > 0.78;
    image.data[i * 4 + 3] = blot ? 90 : 170 + random() * 85;
  }
  context.putImageData(image, 0, 0);
  root.style.setProperty("--ink-mask", `url(${canvas.toDataURL()})`);
}
