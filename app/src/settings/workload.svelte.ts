// SPDX-License-Identifier: AGPL-3.0-or-later
// "Your time": the daily time, easy days and holidays. They sync with the
// library, so each change is saved as it's made, one after another so the
// last one chosen lands last. A save that fails reads the library again.
import type { CoreApi, Holiday, Workload } from "../core/api";

const COULD_NOT_SAVE = "Kata couldn't save that. Try again.";

function sameHoliday(a: Holiday, b: Holiday): boolean {
  return a.from === b.from && a.to === b.to;
}

export class WorkloadSettings {
  readonly #core: CoreApi;
  /** The settings as last saved or chosen; `null` until read. */
  workload = $state<Workload | null>(null);
  problem = $state("");
  #saves: Promise<void> = Promise.resolve();

  constructor(core: CoreApi) {
    this.#core = core;
  }

  async load(): Promise<void> {
    this.workload = await this.#core.workload();
  }

  setDailyMinutes(minutes: number | null): Promise<void> {
    return this.#save({ dailyMinutes: minutes }, "daily_minutes", JSON.stringify(minutes));
  }

  toggleEasyDay(day: number): Promise<void> {
    const days = this.workload?.easyDays ?? [];
    const next = days.includes(day) ? days.filter((d) => d !== day) : [...days, day].sort((a, b) => a - b);
    return this.#save({ easyDays: next }, "easy_days", JSON.stringify(next));
  }

  /** Add days off, `from` to `to` (`YYYY-MM-DD`); `false`, and nothing saved, when they end before they start. */
  async addHoliday(from: string, to: string): Promise<boolean> {
    if (to < from) {
      return false;
    }
    const holidays = this.workload?.holidays ?? [];
    const added = { from, to };
    const next = holidays.some((h) => sameHoliday(h, added)) ? holidays : [...holidays, added].sort((a, b) => a.from.localeCompare(b.from) || a.to.localeCompare(b.to));
    await this.#save({ holidays: next }, "holidays", JSON.stringify(next));
    return true;
  }

  removeHoliday(holiday: Holiday): Promise<void> {
    const next = (this.workload?.holidays ?? []).filter((h) => !sameHoliday(h, holiday));
    return this.#save({ holidays: next }, "holidays", JSON.stringify(next));
  }

  /** Show `change` now, and save it after the saves before it. */
  #save(change: Partial<Workload>, name: string, value: string): Promise<void> {
    if (this.workload) {
      this.workload = { ...this.workload, ...change };
    }
    this.#saves = this.#saves.then(async () => {
      try {
        await this.#core.setSetting(name, value);
        this.problem = "";
      } catch {
        this.problem = COULD_NOT_SAVE;
        await this.load().catch(() => undefined);
      }
    });
    return this.#saves;
  }
}
