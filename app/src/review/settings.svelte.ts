// SPDX-License-Identifier: AGPL-3.0-or-later
// How studying works on this device: grading buttons, typed-answer
// switches, and how many cards each mode asks. Kept under one key and read
// once at start; a value that can't be read falls back to its default.
import type { StudyMode } from "../core/api";
import { readSetting, writeSetting } from "../settings/stored";

export const SETTINGS_KEY = "kata.study";

/** The choices "Cards per session" offers; `null` is All. */
export const CARD_CHOICES: readonly (number | null)[] = [10, 20, 50, null];

export type Buttons = 2 | 4;
export type AccentRule = "count" | "ignore";
export type CardsPerMode = Record<StudyMode, number | null>;

/** Decision 49: 20 in the practice modes, everything in Review due and Cram. */
const DEFAULT_CARDS: Readonly<CardsPerMode> = { flip: null, typed: 20, multiple_choice: 20, match: 20, cram: null };
const MODES = Object.keys(DEFAULT_CARDS) as StudyMode[];

interface Saved {
  buttons: Buttons;
  retry: boolean;
  accents: AccentRule;
  cards: CardsPerMode;
}

function field(saved: unknown, key: string): unknown {
  return typeof saved === "object" && saved !== null && !Array.isArray(saved) ? (saved as Record<string, unknown>)[key] : undefined;
}

function read(storage?: Storage): Saved {
  let saved: unknown = null;
  try {
    saved = JSON.parse(readSetting(SETTINGS_KEY, storage) ?? "null");
  } catch {
    // Unreadable: every default.
  }
  const buttons = field(saved, "buttons");
  const retry = field(saved, "retry");
  const accents = field(saved, "accents");
  const cards = field(saved, "cards");
  const perMode = { ...DEFAULT_CARDS };
  for (const mode of MODES) {
    const value = field(cards, mode);
    if (CARD_CHOICES.includes(value as number | null) && value !== undefined) {
      perMode[mode] = value as number | null;
    }
  }
  return {
    buttons: buttons === 4 ? 4 : 2,
    retry: typeof retry === "boolean" ? retry : true,
    accents: accents === "ignore" ? "ignore" : "count",
    cards: perMode,
  };
}

export class StudySettings {
  readonly #storage: Storage | undefined;
  #saved: Saved;

  constructor(storage?: Storage) {
    this.#storage = storage;
    this.#saved = $state(read(storage));
  }

  /** Two grading buttons (Again, Good) or four (Again, Hard, Good, Easy). */
  get buttons(): Buttons {
    return this.#saved.buttons;
  }

  set buttons(value: Buttons) {
    this.#saved.buttons = value;
    this.#save();
  }

  /** A wrong typed answer may be tried again before the answer shows. */
  get retry(): boolean {
    return this.#saved.retry;
  }

  set retry(value: boolean) {
    this.#saved.retry = value;
    this.#save();
  }

  /** Decision 50: whether accents count in a typed answer. */
  get accents(): AccentRule {
    return this.#saved.accents;
  }

  set accents(value: AccentRule) {
    this.#saved.accents = value;
    this.#save();
  }

  /** Cards per session, by mode; `null` is All. */
  get cards(): Readonly<CardsPerMode> {
    return this.#saved.cards;
  }

  setCards(mode: StudyMode, value: number | null): void {
    if (CARD_CHOICES.includes(value)) {
      this.#saved.cards[mode] = value;
      this.#save();
    }
  }

  #save(): void {
    writeSetting(SETTINGS_KEY, JSON.stringify(this.#saved), this.#storage);
  }
}
