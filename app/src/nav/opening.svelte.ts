// SPDX-License-Identifier: AGPL-3.0-or-later
// What opening found of the writes kept from quitting anyway last time,
// said once, calmly: a file of them that couldn't be read and was set
// aside, or a kept edit that another change to the card stood against.
import type { CoreApi, OpeningNotice } from "../core/api";

/** A notice in words, and the file it names, shown as a path. */
export interface Told {
  words: string;
  file: string | null;
}

/** What `notice` says. */
export function told(notice: OpeningNotice): Told {
  if (notice.kind === "setAside") {
    return { words: "Some changes from last time couldn't be read, so Kata set them aside in", file: notice.file };
  }
  const words = `“${notice.front}” was changed elsewhere, so Kata kept that change rather than your edit from last time.`;
  return notice.keptIn === null ? { words, file: null } : { words: `${words} Your edit is saved in`, file: notice.keptIn };
}

export class OpeningNotices {
  /** What is said now. */
  shown = $state.raw<OpeningNotice[]>([]);
  readonly #core: CoreApi;

  constructor(core: CoreApi) {
    this.#core = core;
  }

  /** Once the library is open: what opening found. A library that didn't open has its own screen. */
  async read(): Promise<void> {
    try {
      const found = await this.#core.openingNotices();
      if (found.length > 0) {
        this.shown = [...this.shown, ...found];
      }
    } catch {
      // Nothing to tell beside the library's own trouble.
    }
  }

  putAway(): void {
    this.shown = [];
  }
}
