// SPDX-License-Identifier: AGPL-3.0-or-later
// An image pasted, dropped or picked becomes a media file, named by its
// content, and a Markdown image naming it. The core reads the type from the
// bytes, and cleans an SVG of anything that could run.
import { CoreError, MAX_MEDIA_BYTES, type CoreApi } from "../core/api";
import type { EditorView } from "@codemirror/view";
import { commands } from "./commands";

export type Kept = { ok: true; src: string } | { ok: false; why: string };

const NOT_AN_IMAGE = "Only PNG, JPEG, GIF, WebP and SVG images can go in cards.";
const TOO_LARGE = "That image is over 20 MB.";
const NO_FIELD = "That image wasn't used, as the card changed while Kata was keeping it.";
const FAILED = "Kata couldn't keep that image. Try again.";

/** Keep `file` as a media file; what a card names it by, or why it can't go in a card. */
export async function keepImage(core: CoreApi, file: File): Promise<Kept> {
  if (file.size > MAX_MEDIA_BYTES) {
    return { ok: false, why: TOO_LARGE };
  }
  try {
    return { ok: true, src: await core.addMedia(new Uint8Array(await file.arrayBuffer())) };
  } catch (error) {
    const detail = error instanceof CoreError ? error.detail : null;
    if (detail?.kind === "notAnImage") {
      return { ok: false, why: NOT_AN_IMAGE };
    }
    return { ok: false, why: detail?.kind === "tooLarge" ? TOO_LARGE : FAILED };
  }
}

/** Where a kept image's Markdown goes: at the cursor, unless the caller says otherwise. */
export type Place = (markdown: string) => void;

/** Keep each of `files` and put it in at the cursor; `refused` hears why one can't go in a card. */
export async function insertImages(core: CoreApi, view: EditorView, files: File[], refused: (why: string) => void, place?: Place): Promise<void> {
  for (const file of files) {
    const kept = await keepImage(core, file);
    if (kept.ok && !place && !view.dom.isConnected) {
      refused(NO_FIELD);
    } else if (kept.ok) {
      (place ?? ((markdown) => commands.insert(view, markdown)))(`![](${kept.src})`);
    } else {
      refused(kept.why);
    }
  }
}

/** Images still being kept, so Add can wait for them before it reads the fields. */
export class ImagesInFlight {
  #pending = new Set<Promise<void>>();

  track(work: Promise<void>): Promise<void> {
    const settled = work.catch(() => undefined);
    this.#pending.add(settled);
    void settled.then(() => this.#pending.delete(settled));
    return work;
  }

  /** Whether an image is still being kept. */
  get busy(): boolean {
    return this.#pending.size > 0;
  }

  /** Resolves once every image started so far has gone in (or been refused). */
  async settled(): Promise<void> {
    while (this.#pending.size > 0) {
      await Promise.all(this.#pending);
    }
  }
}
