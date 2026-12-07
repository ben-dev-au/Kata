// SPDX-License-Identifier: AGPL-3.0-or-later
// An image pasted, dropped or picked becomes a media file, named by its
// content, and a Markdown image naming it. The core reads the type from the
// bytes; SVG is refused for now, as it can carry scripts (decision 53).
import { CoreError, MAX_MEDIA_BYTES, type CoreApi } from "../core/api";

export type Kept = { ok: true; markdown: string } | { ok: false; why: string };

const SVG = "SVG images can't go in cards yet: they can carry scripts. Use PNG, JPEG, GIF or WebP.";
const NOT_AN_IMAGE = "Only PNG, JPEG, GIF and WebP images can go in cards.";
const TOO_LARGE = "That image is over 20 MB.";
const FAILED = "Kata couldn't keep that image. Try again.";

function svg(file: File): boolean {
  return file.type === "image/svg+xml" || /\.svgz?$/i.test(file.name);
}

/** Keep `file` as a media file; the Markdown that shows it, or why it can't go in a card. */
export async function keepImage(core: CoreApi, file: File): Promise<Kept> {
  if (svg(file)) {
    return { ok: false, why: SVG };
  }
  if (file.size > MAX_MEDIA_BYTES) {
    return { ok: false, why: TOO_LARGE };
  }
  try {
    const path = await core.addMedia(new Uint8Array(await file.arrayBuffer()));
    return { ok: true, markdown: `![](${path})` };
  } catch (error) {
    const detail = error instanceof CoreError ? error.detail : null;
    if (detail?.kind === "notAnImage") {
      return { ok: false, why: NOT_AN_IMAGE };
    }
    return { ok: false, why: detail?.kind === "tooLarge" ? TOO_LARGE : FAILED };
  }
}
