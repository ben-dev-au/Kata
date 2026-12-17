// SPDX-License-Identifier: AGPL-3.0-or-later
// The workload settings by the core's rules (`settings.rs`): each setting's
// values, its one stored form, and its default until set.
import { CoreError, DAILY_MINUTES, type Holiday, type Workload } from "./api";

const DEFAULTS: Workload = {
  dailyMinutes: null,
  easyDays: [],
  holidays: [],
  newPerDay: 20,
  earlyDays: 2,
  currentShare: 50,
  currentDays: 14,
  nearDays: 5,
  finalDays: 2,
  finalCards: "likely_forget",
  assistantCards: "drafts",
  toolCards: "straight",
};

/** Whole-number settings and the values each takes. */
const WHOLE: Readonly<Record<string, { key: keyof Workload; from: number; to: number }>> = {
  new_per_day: { key: "newPerDay", from: 0, to: 1_000 },
  early_days: { key: "earlyDays", from: 0, to: 14 },
  current_share: { key: "currentShare", from: 0, to: 100 },
  current_days: { key: "currentDays", from: 1, to: 365 },
  near_days: { key: "nearDays", from: 0, to: 60 },
  final_days: { key: "finalDays", from: 0, to: 14 },
};

const DATE = /^\d{4}-\d{2}-\d{2}$/;

function refused(name: string, value: string): CoreError {
  return new CoreError({ kind: "badInput", message: `${name} can't be ${value}` });
}

function isCount(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0;
}

function isDate(text: unknown): text is string {
  if (typeof text !== "string" || !DATE.test(text)) return false;
  const day = new Date(`${text}T00:00:00Z`);
  return !Number.isNaN(day.getTime()) && day.toISOString().slice(0, 10) === text;
}

/** `workload` with setting `name` read from `value`, JSON text; `badInput` for a name no setting has or a value it can't hold. */
function withSetting(workload: Workload, name: string, value: string): Workload {
  let json: unknown;
  try {
    json = JSON.parse(value);
  } catch {
    throw refused(name, value);
  }
  const whole = WHOLE[name];
  if (whole) {
    if (!isCount(json) || json < whole.from || json > whole.to) throw refused(name, value);
    return { ...workload, [whole.key]: json };
  }
  switch (name) {
    case "daily_minutes":
      if (json !== null && !(isCount(json) && DAILY_MINUTES.includes(json))) throw refused(name, value);
      return { ...workload, dailyMinutes: json };
    case "easy_days": {
      if (!Array.isArray(json) || !json.every((d) => isCount(d) && d >= 1 && d <= 7)) throw refused(name, value);
      return { ...workload, easyDays: [...new Set(json as number[])].sort((a, b) => a - b) };
    }
    case "holidays": {
      const fits = (h: unknown): h is Holiday => {
        if (typeof h !== "object" || h === null) return false;
        const keys = Object.keys(h);
        const { from, to } = h as Record<string, unknown>;
        return keys.length === 2 && isDate(from) && isDate(to) && from <= to;
      };
      if (!Array.isArray(json) || !json.every(fits)) throw refused(name, value);
      const unique = new Map((json as Holiday[]).map((h) => [`${h.from}/${h.to}`, { from: h.from, to: h.to }]));
      return { ...workload, holidays: [...unique.values()].sort((a, b) => (a.from < b.from ? -1 : a.from > b.from ? 1 : a.to < b.to ? -1 : a.to > b.to ? 1 : 0)) };
    }
    case "final_cards":
      if (json !== "likely_forget" && json !== "every_card") throw refused(name, value);
      return { ...workload, finalCards: json };
    case "assistant_cards":
    case "tool_cards":
      if (json !== "drafts" && json !== "straight") throw refused(name, value);
      return { ...workload, [name === "assistant_cards" ? "assistantCards" : "toolCards"]: json };
    default:
      throw new CoreError({ kind: "badInput", message: `no setting is named ${JSON.stringify(name)}` });
  }
}

/** `value` checked for setting `name` and written in its one stored form. */
export function normalisedSetting(name: string, value: string): string {
  const read = withSetting(DEFAULTS, name, value);
  const whole = WHOLE[name];
  if (whole) return String(read[whole.key] as number);
  switch (name) {
    case "daily_minutes":
      return JSON.stringify(read.dailyMinutes);
    case "easy_days":
      return JSON.stringify(read.easyDays);
    case "final_cards":
      return JSON.stringify(read.finalCards);
    case "assistant_cards":
      return JSON.stringify(read.assistantCards);
    case "tool_cards":
      return JSON.stringify(read.toolCards);
    default:
      return JSON.stringify(read.holidays);
  }
}

/** The workload settings by name, each its default until set; a value that doesn't fit is ignored. */
export function workloadOf(settings: ReadonlyMap<string, string>): Workload {
  let workload: Workload = { ...DEFAULTS };
  for (const [name, value] of settings) {
    try {
      workload = withSetting(workload, name, value);
    } catch {
      // A bad value from elsewhere is ignored, not an error.
    }
  }
  return workload;
}
