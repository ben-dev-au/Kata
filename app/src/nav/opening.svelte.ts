// SPDX-License-Identifier: AGPL-3.0-or-later
// What opening found of the writes kept from quitting anyway last time,
// said once, calmly: a file of them that couldn't be read and was set
// aside, or a kept edit that another change to the card stood against.
import type { CoreApi, OpeningNotice } from "../core/api";

/**
 * A notice in words, the file it names, and what follows the file: where
 * it is, in Kata's data folder. Never a path, which would name the
 * person's own folders.
 */
export interface Told {
  words: string;
  file: string | null;
  after: string;
}

const IN_DATA_FOLDER = "in Kata's data folder.";

/** What `notice` says. */
export function told(notice: OpeningNotice): Told {
  if (notice.kind === "waitedForCommand") {
    const words = notice.finished
      ? "Kata waited for a kata command or an assistant to finish with your cards before it opened, so the two didn't change them at once."
      : "A kata command or an assistant was still working on your cards after 15 seconds, so Kata opened anyway. If it was an import, look for cards added twice.";
    return { words, file: null, after: "" };
  }
  if (notice.kind === "stillSaving") {
    return { words: "Some changes from last time are still being saved.", file: null, after: "" };
  }
  if (notice.kind === "keptWaiting") {
    return {
      words: "Some changes from last time are waiting to be saved. Kata saves them the next time it opens with its data folder to itself.",
      file: null,
      after: "",
    };
  }
  if (notice.kind === "notRemoved") {
    return { words: "Your changes from last time are all saved, but Kata couldn't remove", file: notice.file, after: IN_DATA_FOLDER };
  }
  if (notice.kind === "setAside") {
    return { words: "Some changes from last time couldn't be read, so Kata set them aside as", file: notice.file, after: IN_DATA_FOLDER };
  }
  if (notice.kind === "leftAsItWas") {
    return { words: "Some changes from last time couldn't be saved yet. Kata left them as they were in", file: notice.file, after: IN_DATA_FOLDER };
  }
  const card = notice.front === "" ? null : `“${notice.front}”`;
  const words = {
    changedElsewhere: `${card ?? "A card"} was changed elsewhere, so Kata kept that change rather than your edit from last time.`,
    cardDeleted: `${card ?? "A card"} was deleted elsewhere, so your edit to it from last time wasn't applied.`,
    deckDeleted: `Your edit to ${card ?? "a card"} from last time moved it to a deck that was deleted elsewhere, so Kata left the card as it was.`,
  }[notice.why];
  return notice.keptIn === null ? { words, file: null, after: "" } : { words: `${words} Your edit is saved in`, file: notice.keptIn, after: IN_DATA_FOLDER };
}

export class OpeningNotices {
  /** What is said now. */
  shown = $state.raw<OpeningNotice[]>([]);
  readonly #core: CoreApi;
  /** Called once the kept writes still being saved are written: what the page shows was read without them. */
  readonly #keptWritten: () => void;

  constructor(core: CoreApi, keptWritten: () => void = () => undefined) {
    this.#core = core;
    this.#keptWritten = keptWritten;
  }

  /**
   * Once the library is open: what opening found. A library that didn't
   * open has its own screen. Kept writes still being saved are said so
   * until they are, and then what saving them found is said.
   */
  async read(): Promise<void> {
    try {
      const found = await this.#core.openingNotices();
      if (found.length > 0) {
        this.shown = [...this.shown, ...found];
      }
      if (found.some((n) => n.kind === "stillSaving")) {
        void this.#onceKeptWritten();
      }
    } catch {
      // Nothing to tell beside the library's own trouble.
    }
  }

  /** Once the kept writes still being saved are written: say no more of that, say what writing them found, and have the page read again. */
  async #onceKeptWritten(): Promise<void> {
    try {
      const later = await this.#core.keptWritten();
      this.shown = [...this.shown.filter((n) => n.kind !== "stillSaving"), ...later];
      this.#keptWritten();
    } catch {
      // The library's own trouble is told by its own screen.
    }
  }

  putAway(): void {
    this.shown = [];
  }
}
