// SPDX-License-Identifier: AGPL-3.0-or-later
// A picture card's front as the core draws it (`crates/kata-render/src/picture.rs`),
// for `FakeCore` only.
import { percent, readPicture, type PictureBox } from "../card/picture";

function boxHtml(box: PictureBox, escape: (text: string) => string): string {
  const said = [`class="kata-box"`];
  if (box.numbers.length > 0) said.push(`data-box="${box.numbers.join(" ")}"`);
  said.push(`data-form="${box.form}"`, `data-at="${[box.left, box.top, box.width, box.height].map(percent).join(" ")}"`);
  if (box.turn !== 0) said.push(`data-turn="${String(box.turn)}"`);
  if (box.form === "polygon") said.push(`data-points="${box.points.join(" ")}"`);
  if (box.covers) said.push(`data-covers=""`);
  if (box.name !== "") said.push(`data-name="${escape(box.name)}"`);
  return `<span ${said.join(" ")}></span>`;
}

/** The front as HTML: `field` draws its question, `escape` its words. */
export function pictureHtml(front: string, field: (text: string) => string, escape: (text: string) => string): string {
  const { question, image, boxes } = readPicture(front);
  if (!image) {
    return field(question);
  }
  return `${field(question)}<div class="kata-picture"><img src="${escape(image.src)}" alt="${escape(image.alt)}">${boxes.map((b) => boxHtml(b, escape)).join("")}</div>`;
}

/** What a search of the front reads: its question, its picture's words and its boxes' names. */
export function pictureWords(front: string): string {
  const { question, image, boxes } = readPicture(front);
  return [question, image?.line ?? "", ...boxes.map((b) => b.name)].join("\n");
}
