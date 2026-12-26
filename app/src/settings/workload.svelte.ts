// SPDX-License-Identifier: AGPL-3.0-or-later
// "Your time": the daily time, easy days, holidays and the study settings
// that sync. They sync with the library, so each change is saved as it's
// made, one after another so the last one chosen lands last. A save that
// fails reads the library again. The app has one of these, so a page closed
// with saves waiting and opened again carries on from them.
import type { Arrival, CoreApi, FinalCards, Holiday, SettingName, Workload } from "../core/api";

const COULD_NOT_SAVE = "Kata couldn't save that. Try again.";

/** The study settings that are a whole number, by the name each syncs under. */
const NUMBER_SETTINGS = {
  newPerDay: "new_per_day",
  earlyDays: "early_days",
  currentShare: "current_share",
  currentDays: "current_days",
  nearDays: "near_days",
  finalDays: "final_days",
} as const satisfies Partial<Record<keyof Workload, SettingName>>;

export type NumberSetting = keyof typeof NUMBER_SETTINGS;

type ProblemName = "problem" | "arrivalProblem";

/** Whether Connections sets it, not Daily time. */
function isArrival(name: SettingName): boolean {
  return name === "assistant_cards" || name === "tool_cards";
}

function sameHoliday(a: Holiday, b: Holiday): boolean {
  return a.from === b.from && a.to === b.to;
}

export class WorkloadSettings {
  readonly #core: CoreApi;
  /** The settings as last saved or chosen; `null` until read. */
  workload = $state<Workload | null>(null);
  /** What Daily time says of its last save. */
  problem = $state("");
  /** What Connections says of its own, how new cards arrive. */
  arrivalProblem = $state("");
  /** The problems their page has shown: one that came after it closed waits for it to open again. */
  #shown: ProblemName[] = [];
  /** The dates of a holiday not added yet: kept when its page closes, as a window made narrower does. */
  typed = $state<Holiday>({ from: "", to: "" });
  #saves: Promise<unknown> = Promise.resolve();
  /** Saves chosen and not yet finished. */
  #waiting = 0;
  /** Saves finished, whether or not they were kept. */
  #finished = 0;
  /** The settings that failed to save among those waiting. */
  #failed: SettingName[] = [];
  /** Changes chosen and not yet saved, in the order chosen: shown over what a read finds. */
  #unsaved: Partial<Workload>[] = [];

  /** Called once no save is left waiting: what the library shows (each deck's new cards) may have changed. */
  readonly #saved: () => Promise<void>;

  constructor(core: CoreApi, saved: () => Promise<void> = () => Promise.resolve()) {
    this.#core = core;
    this.#saved = saved;
  }

  /**
   * Read them for a page just drawn; a problem an earlier page showed is over
   * with. One drawn beneath the page on `top` leaves what that one shows.
   */
  open(top = true): Promise<void> {
    if (top && this.#waiting === 0) {
      this.workload = null;
      for (const name of this.#shown) this[name] = "";
      this.#shown = [];
    }
    return this.load();
  }

  /** The page that says `name` has it on screen. */
  showing(name: ProblemName): void {
    if (this[name] !== "" && !this.#shown.includes(name)) this.#shown.push(name);
  }

  async load(): Promise<void> {
    let read: Workload;
    let finished: number;
    do {
      finished = this.#finished;
      read = await this.#core.workload();
      // A save that finished meanwhile may not be in what was read.
    } while (finished !== this.#finished);
    this.workload = this.#unsaved.reduce<Workload>((shown, change) => ({ ...shown, ...change }), read);
  }

  setDailyMinutes(minutes: number | null): Promise<boolean> {
    return this.#save({ dailyMinutes: minutes }, "daily_minutes", JSON.stringify(minutes));
  }

  setFinalCards(cards: FinalCards): Promise<boolean> {
    return this.#save({ finalCards: cards }, "final_cards", JSON.stringify(cards));
  }

  /** How cards from assistants, or from other apps, arrive. */
  setArrival(from: "assistants" | "tools", arrival: Arrival): Promise<boolean> {
    return from === "assistants"
      ? this.#save({ assistantCards: arrival }, "assistant_cards", JSON.stringify(arrival))
      : this.#save({ toolCards: arrival }, "tool_cards", JSON.stringify(arrival));
  }

  toggleEasyDay(day: number): Promise<boolean> {
    const days = this.workload?.easyDays ?? [];
    const next = days.includes(day) ? days.filter((d) => d !== day) : [...days, day].sort((a, b) => a - b);
    return this.#save({ easyDays: next }, "easy_days", JSON.stringify(next));
  }

  /** Add days off, `from` to `to` (`YYYY-MM-DD`); `false` when they weren't saved, as when they end before they start. */
  async addHoliday(from: string, to: string): Promise<boolean> {
    if (to < from) {
      return false;
    }
    const holidays = this.workload?.holidays ?? [];
    const added = { from, to };
    const next = holidays.some((h) => sameHoliday(h, added)) ? holidays : [...holidays, added].sort((a, b) => a.from.localeCompare(b.from) || a.to.localeCompare(b.to));
    return this.#save({ holidays: next }, "holidays", JSON.stringify(next));
  }

  /** Set one of the study settings that are a whole number. */
  setNumber(key: NumberSetting, value: number): Promise<boolean> {
    return this.#save({ [key]: value }, NUMBER_SETTINGS[key], JSON.stringify(value));
  }

  removeHoliday(holiday: Holiday): Promise<boolean> {
    const next = (this.workload?.holidays ?? []).filter((h) => !sameHoliday(h, holiday));
    return this.#save({ holidays: next }, "holidays", JSON.stringify(next));
  }

  /** Say `problem` on the page that sets `name`. */
  #say(name: SettingName, problem: string): void {
    const on = isArrival(name) ? "arrivalProblem" : "problem";
    this[on] = problem;
    this.#shown = this.#shown.filter((other) => other !== on);
  }

  /**
   * Show `change` now, and save it after the saves before it. After a save
   * fails, the library is read again once no save is left waiting, so what
   * is shown ends as what is saved, choices made meanwhile included; one
   * made while that read runs is shown over what it finds, and saved after.
   * Resolves to whether `change` itself was saved.
   */
  #save(change: Partial<Workload>, name: SettingName, value: string): Promise<boolean> {
    if (this.workload) {
      this.workload = { ...this.workload, ...change };
    }
    this.#waiting += 1;
    this.#unsaved.push(change);
    const saved = this.#saves.then(async () => {
      let kept = true;
      try {
        await this.#core.setSetting(name, value);
        if (!this.#failed.some((other) => isArrival(other) === isArrival(name))) {
          this.#say(name, "");
        }
      } catch {
        kept = false;
        this.#say(name, COULD_NOT_SAVE);
        this.#failed.push(name);
      }
      this.#unsaved = this.#unsaved.filter((c) => c !== change);
      this.#waiting -= 1;
      this.#finished += 1;
      if (this.#waiting > 0) {
        return kept;
      }
      if (this.#failed.length > 0) {
        this.#failed = [];
        await this.load().catch(() => undefined);
      }
      await this.#saved();
      return kept;
    });
    this.#saves = saved;
    return saved;
  }
}
