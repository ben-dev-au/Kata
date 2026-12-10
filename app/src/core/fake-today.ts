// SPDX-License-Identifier: AGPL-3.0-or-later
// Today's view by the core's rules (`store/today.rs`), over `FakeCore`'s
// made-up rows. With no daily time: everything due, then the day's new
// cards. With one: current topics get their share of the day (half, or
// three quarters while an assessment within days has must-learn cards
// unseen), older cards the rest, must-learn first on each side, each prompt
// costing the time recent answers took.
import { CoreError, MAX_PAGE, type DayInfo, type DeckPlan, type PromptRef, type StudyPage, type StudyPrompt, type StudyQuery, type Today, type Workload } from "./api";

const DAY_MS = 86_400_000;
const NOT_NEAR = 63;
const NICE = 64;
const OLDER = 128;
const MOST_DAYS = 3_660;
/**
 * An assessment's last days' extra prompts take a group of their own after every current one, due or new, must-learn or nice, so they have only the time the day's other current work leaves. They never count as waiting.
 * Its own bit, above the others, puts it after every current group; neither `NICE` nor `OLDER` is set, and its rank is `NOT_NEAR`, so no test of a bit reads it as nice, older or near.
 */
const AHEAD = 0x100 | NOT_NEAR;
/** Each answer counts as 2 to 60 s. */
const SHORTEST_MS = 2_000;
const LONGEST_MS = 60_000;
/** Seen prompts: the last 500 answers, once there are 50; 10 s until then. */
const SEEN = { last: 500, enough: 50, default: 10_000 };
/** New prompts: the last 100 first answers, once there are 20; 25 s until then. */
const NEW = { last: 100, enough: 20, default: 25_000 };

/** The most prompts listed to study early. */
const MOST_EARLY = 2_000;

/** A prompt that can be studied (its card live, not suspended, in a deck). */
export interface TodayPrompt {
  card: string;
  key: string;
  /** Its place in the card's order. */
  ord: number;
  deck: string;
  due: number | null;
  /** When its card was added (ms). */
  added: number;
  nice: boolean;
}

/** One answer, every device's. */
export interface TodayAnswer {
  card: string;
  key: string;
  at: number;
  durationMs: number;
  /** Not undone. */
  live: boolean;
}

export interface TodaySource {
  prompts: readonly TodayPrompt[];
  answers: readonly TodayAnswer[];
  /** Each live deck's assessment dates, sorted. */
  assessments: ReadonlyMap<string, readonly string[]>;
  /** Cards first answered today. */
  begun: ReadonlySet<string>;
  workload: Workload;
  /**
   * Answers given but not yet written (a write failed), read as they will
   * be once they are, as the core's: their prompts aren't offered nor
   * counted as due or new, and their time counts as used.
   */
  waiting?: readonly TodayAnswer[];
}

/** Each prompt with an answer waiting, as `card/key`. */
function waitingIn(source: TodaySource): Set<string> {
  return new Set((source.waiting ?? []).map((a) => `${a.card}/${a.key}`));
}

/** The time today's answers took, undone ones left out, and the waiting ones'. */
function usedOn(source: TodaySource, day: DayInfo): number {
  return [...source.answers, ...(source.waiting ?? [])]
    .filter((a) => a.live && a.at >= day.dayStart && a.at < day.nextDayStart)
    .reduce((s, a) => s + a.durationMs, 0);
}

/** A prompt's place in the day's order. */
interface Place {
  group: number;
  isNew: boolean;
  sort: number;
  card: string;
  ord: number;
}

export interface Offered {
  at: Place;
  prompt: PromptRef;
  deck: string;
}

function compareText(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function compare(a: Place, b: Place): number {
  return a.group - b.group || Number(a.isNew) - Number(b.isNew) || a.sort - b.sort || compareText(a.card, b.card) || a.ord - b.ord;
}

function badInput(message: string): CoreError {
  return new CoreError({ kind: "badInput", message });
}

/** `localDay` as `YYYY-MM-DD`. */
function dateOf(localDay: number): string {
  return new Date(localDay * DAY_MS).toISOString().slice(0, 10);
}

/** 1 Monday to 7 Sunday. */
function weekdayOf(localDay: number): number {
  return ((((localDay + 3) % 7) + 7) % 7) + 1;
}

/** The median of the newest `last` of `times`, newest first, or `fallback` with fewer than `enough`. */
function estimate(times: number[], rule: { last: number; enough: number; default: number }): number {
  const recent = times.slice(0, rule.last).map((t) => Math.min(LONGEST_MS, Math.max(SHORTEST_MS, t)));
  if (recent.length < rule.enough) return rule.default;
  recent.sort((a, b) => a - b);
  const mid = Math.floor(recent.length / 2);
  return recent.length % 2 === 1 ? (recent[mid] ?? 0) : Math.floor(((recent[mid - 1] ?? 0) + (recent[mid] ?? 0)) / 2);
}

/** Seen and new prompts' times: medians of recent answers not undone. */
export function answerTimes(answers: readonly TodayAnswer[]): { seenMs: number; newMs: number } {
  const live = answers.filter((a) => a.live).sort((a, b) => b.at - a.at);
  const firstAt = new Map<string, number>();
  for (const a of live) {
    const key = `${a.card}/${a.key}`;
    firstAt.set(key, Math.min(firstAt.get(key) ?? Infinity, a.at));
  }
  const first = (a: TodayAnswer) => firstAt.get(`${a.card}/${a.key}`) === a.at;
  return {
    seenMs: estimate(live.filter((a) => !first(a)).map((a) => a.durationMs), SEEN),
    newMs: estimate(live.filter(first).map((a) => a.durationMs), NEW),
  };
}

/** `YYYY-MM-DD` as a local day. */
function dayOf(date: string): number {
  return Math.floor(Date.parse(`${date}T00:00:00Z`) / DAY_MS);
}

/** The time a day gives: none on a holiday, half on an easy day (rounded down to whole minutes), `null` with no daily time. */
function dayBudget(workload: Workload, localDay: number): number | null {
  const date = dateOf(localDay);
  if (workload.holidays.some((h) => h.from <= date && date <= h.to)) return 0;
  if (workload.dailyMinutes === null) return null;
  const minutes = workload.easyDays.includes(weekdayOf(localDay)) ? Math.floor(workload.dailyMinutes / 2) : workload.dailyMinutes;
  return minutes * 60_000;
}

/** The holidays as runs of local days: those that overlap or follow on joined, in date order. */
function holidayRuns(workload: Workload): [number, number][] {
  const spans = workload.holidays.map((h): [number, number] => [dayOf(h.from), dayOf(h.to)]).sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const runs: [number, number][] = [];
  for (const [from, to] of spans) {
    const last = runs[runs.length - 1];
    if (last && from <= last[1] + 1) last[1] = Math.max(last[1], to);
    else runs.push([from, to]);
  }
  return runs;
}

/** The last local day of the holiday `localDay` falls in, or `null`. */
export function holidayEnd(workload: Workload, localDay: number): number | null {
  return holidayRuns(workload).find(([from, to]) => from <= localDay && localDay <= to)?.[1] ?? null;
}

/** From `earlyDays` before a holiday, the prompts that fall due during it, soonest first, leaving out those `taken` today and any answered after `since` (a session's start), as an answer moves its due time but may leave it in the holiday. */
function early(source: TodaySource, day: DayInfo, taken: readonly Offered[], since: number): Offered[] {
  const next = holidayRuns(source.workload).find(([from]) => from > day.localDay);
  if (!next) return [];
  const ahead = next[0] - day.localDay;
  if (ahead > source.workload.earlyDays) return [];
  const start = day.nextDayStart + (ahead - 1) * DAY_MS;
  const end = day.nextDayStart + (next[1] - day.localDay) * DAY_MS;
  const given = new Set([...taken.map((o) => `${o.prompt.card}/${o.prompt.key}`), ...waitingIn(source)]);
  for (const a of source.answers) {
    if (a.live && a.at > since) given.add(`${a.card}/${a.key}`);
  }
  return source.prompts
    .filter((p) => p.due !== null && p.due >= start && p.due < end && !given.has(`${p.card}/${p.key}`))
    .map((p) => offered(p, 0))
    .sort((a, b) => compare(a.at, b.at))
    .slice(0, MOST_EARLY);
}

function byDeck(places: readonly Offered[]): [string, number][] {
  const counts = new Map<string, number>();
  for (const p of places) counts.set(p.deck, (counts.get(p.deck) ?? 0) + 1);
  return [...counts.entries()].sort((a, b) => compareText(a[0], b[0]));
}

function offered(p: TodayPrompt, group: number): Offered {
  const isNew = p.due === null;
  return { at: { group, isNew, sort: isNew ? 0 : (p.due ?? 0), card: p.card, ord: p.ord }, prompt: { card: p.card, key: p.key }, deck: p.deck };
}

/** What the day offers, with each prompt's place, for prompts due by `dueBy`. */
export function offer(source: TodaySource, day: DayInfo, dueBy: number): { today: Today; places: Offered[]; early: Offered[] } {
  const length = day.nextDayStart - day.dayStart;
  if (!(length >= 20 * 3_600_000 && length <= 28 * 3_600_000)) throw badInput(`a day can't last ${String(length)} ms`);
  const end = holidayEnd(source.workload, day.localDay);
  if (end !== null) {
    const limited = source.workload.dailyMinutes !== null;
    const used = usedOn(source, day);
    const today: Today = { budgetMs: limited ? 0 : null, usedMs: used, offered: [], byDeck: [], minutesLeft: limited ? 0 : null, catchingUpDays: null, niceWaiting: 0, holidayUntil: end, early: [], plans: [] };
    return { today, places: [], early: [] };
  }
  const found = offerOn(source, day, dueBy);
  const listed = early(source, day, found.places, dueBy);
  found.today.early = listed.map((o) => o.prompt);
  return { ...found, early: listed };
}

function offerOn(source: TodaySource, day: DayInfo, dueBy: number): { today: Today; places: Offered[] } {
  const { workload } = source;
  const prompts = source.prompts;
  const waiting = waitingIn(source);
  const answered = (p: { card: string; key: string }) => waiting.has(`${p.card}/${p.key}`);
  const isDue = (p: TodayPrompt) => p.due !== null && p.due <= dueBy;
  if (workload.dailyMinutes === null) {
    const due = prompts.filter(isDue).map((p) => offered(p, 0));
    const left = Math.max(0, workload.newPerDay - source.begun.size);
    const others = [...new Set(prompts.filter((p) => p.due === null && !source.begun.has(p.card)).map((p) => p.card))].sort(compareText).slice(0, left);
    const allowed = new Set([...source.begun, ...others]);
    const fresh = prompts.filter((p) => p.due === null && allowed.has(p.card)).map((p) => offered(p, 0));
    // An answer waiting has its prompt answered; a new card it begins keeps its slot.
    const places = [...due, ...fresh].filter((o) => !answered(o.prompt)).sort((a, b) => compare(a.at, b.at));
    const used = usedOn(source, day);
    return {
      today: { budgetMs: null, usedMs: used, offered: places.map((p) => p.prompt), byDeck: byDeck(places), minutesLeft: null, catchingUpDays: null, niceWaiting: 0, holidayUntil: null, early: [], plans: [] },
      places,
    };
  }
  const budget = dayBudget(workload, day.localDay) ?? 0;
  const times = answerTimes(source.answers);
  const today = dateOf(day.localDay);
  const lastNear = dateOf(day.localDay + workload.nearDays);
  const coming = new Set<string>();
  const nearDates: [string, string][] = [];
  for (const [deck, dates] of source.assessments) {
    const next = dates.find((d) => d >= today);
    if (next === undefined) continue;
    coming.add(deck);
    if (next <= lastNear) nearDates.push([next, deck]);
  }
  nearDates.sort((a, b) => compareText(a[0], b[0]) || compareText(a[1], b[1]));
  const cut = day.dayStart - workload.currentDays * DAY_MS;
  const byPrompt = new Map(prompts.map((p) => [`${p.card}/${p.key}`, p]));
  const isCurrent = (p: TodayPrompt) => p.added >= cut || coming.has(p.deck);
  let usedCurrent = 0;
  let usedOlder = 0;
  for (const a of [...source.answers, ...(source.waiting ?? [])]) {
    if (!a.live || a.at < day.dayStart || a.at >= day.nextDayStart) continue;
    const p = byPrompt.get(`${a.card}/${a.key}`);
    if (p && isCurrent(p)) usedCurrent += a.durationMs;
    else usedOlder += a.durationMs;
  }
  const used = usedCurrent + usedOlder;
  const asked = prompts.filter((p) => isDue(p) || p.due === null);
  // A near deck's rank is its place among all near decks, learned ones too,
  // so ranks hold still while a session answers a deck's last card. Decks
  // past the last rank share it, so none is passed over.
  const near = new Map<string, number>();
  for (const [place, [, deck]] of nearDates.entries()) {
    if (asked.some((p) => p.deck === deck && p.due === null && !p.nice)) near.set(deck, Math.min(place, NOT_NEAR - 1));
  }
  // Decision 96, as in the core: each assessed deck's new prompts spread
  // over the days before its last days; in those, its seen prompts not due
  // nor answered today that are likely forgotten by the date (or every one),
  // weakest first, in a group after every current one. With no memory model here,
  // a prompt due by the date's morning stands for one likely forgotten, and
  // due order for weakest first.
  const firstAt = new Map<string, number>();
  const lastAt = new Map<string, number>();
  for (const a of source.answers) {
    if (!a.live) continue;
    const id = `${a.card}/${a.key}`;
    firstAt.set(id, Math.min(firstAt.get(id) ?? Infinity, a.at));
    lastAt.set(id, Math.max(lastAt.get(id) ?? -Infinity, a.at));
  }
  const newToday = new Map<string, number>();
  const plans: DeckPlan[] = [];
  /** Each spread's days, today the first, and the new prompts a day with some time learns. */
  const spreads = new Map<string, { days: number; share: (time: number) => number }>();
  const extras: Offered[] = [];
  for (const [deck, dates] of source.assessments) {
    const next = dates.find((d) => d >= today);
    if (next === undefined) continue;
    const daysTo = dayOf(next) - day.localDay;
    if (daysTo < 1) continue;
    const mine = prompts.filter((p) => p.deck === deck);
    const unseen = mine.filter((p) => p.due === null).length;
    const begun = mine.filter((p) => {
      const at = firstAt.get(`${p.card}/${p.key}`);
      return at !== undefined && at >= day.dayStart && at < day.nextDayStart;
    }).length;
    const spreadDays = Math.max(0, daysTo - workload.finalDays);
    if (spreadDays > 0) {
      // Shared by each day's time: none on a holiday, half on an easy day.
      const dayTimes = Array.from({ length: spreadDays }, (_, n) => dayBudget(workload, day.localDay + n) ?? 0);
      const all = Math.max(1, dayTimes.reduce((a, b) => a + b, 0));
      const share = (time: number) => Math.ceil(((unseen + begun) * time) / all);
      newToday.set(deck, Math.max(0, share(dayTimes[0] ?? 0) - begun));
      let last = dayTimes.length - 1;
      while (last >= 0 && (dayTimes[last] ?? 0) === 0) last -= 1;
      const fullDay = share((workload.dailyMinutes ?? 0) * 60_000);
      if (unseen > 0 && last >= 0) spreads.set(deck, { days: spreadDays, share });
      if (unseen > 0 && last >= 0) plans.push({ deck, newPrompts: unseen + begun, until: dateOf(day.localDay + last), minutesADay: Math.ceil((fullDay * times.newMs) / 60_000) });
      continue;
    }
    newToday.set(deck, unseen);
    const dateMs = day.nextDayStart + (daysTo - 1) * DAY_MS;
    for (const p of mine) {
      const last = lastAt.get(`${p.card}/${p.key}`);
      if (p.due === null || p.due <= dueBy || last === undefined || last >= day.dayStart) continue;
      if (workload.finalCards === "likely_forget" && p.due > dateMs) continue;
      extras.push({ at: { group: AHEAD, isNew: false, sort: p.due, card: p.card, ord: p.ord }, prompt: { card: p.card, key: p.key }, deck });
    }
  }
  // An answer waiting has its prompt answered already: not offered, nor waiting.
  extras.splice(0, extras.length, ...extras.filter((o) => !answered(o.prompt)));
  const extra = new Set(extras.map((o) => `${o.prompt.card}/${o.prompt.key}`));
  const isExtra = (o: Offered) => extra.has(`${o.prompt.card}/${o.prompt.key}`);
  const share = near.size > 0 ? 75 : workload.currentShare;
  const all: Offered[] = [...extras];
  const older: Offered[] = [];
  for (const p of asked) {
    if (answered(p)) continue;
    const nice = p.nice ? NICE : 0;
    const rank = near.get(p.deck);
    if (rank !== undefined) all.push(offered(p, rank | nice));
    else if (isCurrent(p)) all.push(offered(p, NOT_NEAR | nice));
    else older.push(offered(p, OLDER | nice));
  }
  all.sort((a, b) => compare(a.at, b.at));
  // An assessed deck's new prompts past its share for today wait.
  const newLeft = new Map(newToday);
  const heldBack: Offered[] = [];
  const current = all.filter((o) => {
    const n = newLeft.get(o.deck);
    if (n === undefined || !o.at.isNew) return true;
    newLeft.set(o.deck, n - 1);
    if (n > 0) return true;
    heldBack.push(o);
    return false;
  });
  older.sort((a, b) => compare(a.at, b.at));
  const cost = (o: Offered) => (o.at.isNew ? times.newMs : times.seenMs);
  const currentBudget = Math.floor((budget * share) / 100);
  let spent = used;
  let spentCurrent = usedCurrent;
  let takenCurrent = 0;
  let takenOlder = 0;
  for (let c = current[takenCurrent]; c; c = current[takenCurrent]) {
    const t = cost(c);
    if (spentCurrent + t > currentBudget || spent + t > budget) break;
    spent += t;
    spentCurrent += t;
    takenCurrent += 1;
  }
  for (let c = older[takenOlder]; c; c = older[takenOlder]) {
    const t = cost(c);
    if (spent + t > budget) break;
    spent += t;
    takenOlder += 1;
  }
  for (let c = current[takenCurrent]; c; c = current[takenCurrent]) {
    const t = cost(c);
    if (spent + t > budget) break;
    spent += t;
    takenCurrent += 1;
  }
  if (takenCurrent === 0 && takenOlder === 0 && used < budget) {
    if (current.length > 0) takenCurrent = 1;
    else if (older.length > 0) takenOlder = 1;
  }
  const places = [...current.slice(0, takenCurrent), ...older.slice(0, takenOlder)];
  // Prompts offered ahead of their time count as neither due nor waiting.
  const dueOffered = places.filter((p) => !p.at.isNew && !isExtra(p)).length;
  const dueAll = prompts.filter((p) => isDue(p) && !answered(p)).length;
  let catchingUpDays: number | null = null;
  if (dueAll > dueOffered) {
    // Each later day shared as the offer shares one, over what waits in the
    // day's order, as in the core: current up to its share (three quarters
    // while a near deck has must-learn cards to learn), older up to the
    // day's time, then current again, in whole prompts that stop at the
    // first that doesn't fit. New cards that come before due ones hold them
    // back here too. What waits is counted by group and kind, keyed
    // `group * 2 + (new ? 1 : 0)` so the keys sort in the day's order.
    // A spread's own unseen prompts aren't waiting: each day its share for
    // that day joins what waits, must-learn then nice, and once its days are
    // over all it has left.
    const left = new Map<number, number>();
    const ahead = new Map<string, { days: number; share: (time: number) => number; mustKey: number; niceKey: number; must: number; nice: number }>();
    for (const o of [...current.slice(takenCurrent), ...older.slice(takenOlder), ...heldBack]) {
      if (isExtra(o)) continue;
      const spread = spreads.get(o.deck);
      if (spread && o.at.isNew) {
        const a = ahead.get(o.deck) ?? { ...spread, mustKey: (o.at.group & ~NICE) * 2 + 1, niceKey: (o.at.group | NICE) * 2 + 1, must: 0, nice: 0 };
        if ((o.at.group & NICE) !== 0) a.nice += 1;
        else a.must += 1;
        ahead.set(o.deck, a);
        continue;
      }
      const key = o.at.group * 2 + (o.at.isNew ? 1 : 0);
      left.set(key, (left.get(key) ?? 0) + 1);
    }
    const inOrder = () => [...left.entries()].sort((a, b) => a[0] - b[0]);
    const each = (key: number) => Math.max(1, key % 2 === 1 ? times.newMs : times.seenMs);
    const takeInOrder = (isOlder: boolean, room: number): number => {
      let used = 0;
      for (const [key, n] of inOrder()) {
        if ((((key >> 1) & OLDER) !== 0) !== isOlder || n === 0) continue;
        const k = Math.min(n, Math.floor((room - used) / each(key)));
        left.set(key, n - k);
        used += k * each(key);
        if (n > k) break;
      }
      return used;
    };
    /** A near deck with no must-learn card left to learn is near no more. */
    const endLearnedNear = () => {
      const learned = inOrder().filter(([key]) => {
        const rank = (key >> 1) & ~NICE;
        return rank < NOT_NEAR && (left.get(rank * 2 + 1) ?? 0) === 0;
      });
      for (const [key, n] of learned) {
        left.delete(key);
        const to = (NOT_NEAR | ((key >> 1) & NICE)) * 2 + (key % 2);
        left.set(to, (left.get(to) ?? 0) + n);
      }
    };
    const dueWaits = () => inOrder().some(([key, n]) => key % 2 === 0 && n > 0);
    let days = 1;
    while (dueWaits() && days < MOST_DAYS) {
      const dayMs = dayBudget(workload, day.localDay + days) ?? 0;
      for (const a of ahead.values()) {
        const k = days < a.days ? Math.min(a.share(dayMs), a.must + a.nice) : a.must + a.nice;
        const must = Math.min(k, a.must);
        const nice = Math.min(k - must, a.nice);
        if (must > 0) left.set(a.mustKey, (left.get(a.mustKey) ?? 0) + must);
        if (nice > 0) left.set(a.niceKey, (left.get(a.niceKey) ?? 0) + nice);
        a.must -= must;
        a.nice -= nice;
      }
      endLearnedNear();
      const isNear = inOrder().some(([key, n]) => key >> 1 < NOT_NEAR && key % 2 === 1 && n > 0);
      const dayShare = isNear ? 75 : Math.min(100, workload.currentShare);
      let used = takeInOrder(false, Math.floor((dayMs * dayShare) / 100));
      used += takeInOrder(true, dayMs - used);
      used += takeInOrder(false, dayMs - used);
      if (used === 0 && dayMs > 0) {
        // A day too short for any prompt still offers one: current sorts first.
        const first = inOrder().find(([, n]) => n > 0);
        if (first) left.set(first[0], first[1] - 1);
      }
      days += 1;
    }
    catchingUpDays = days;
  }
  // Home counts cards (decision 83): a card waits while any of its nice prompts is left out.
  const offeredKeys = new Set([...places.map((p) => `${p.prompt.card}/${p.prompt.key}`), ...waiting]);
  const niceWaiting = new Set(prompts.filter((p) => p.nice && (isDue(p) || p.due === null) && !offeredKeys.has(`${p.card}/${p.key}`)).map((p) => p.card)).size;
  const left = Math.max(0, budget - used);
  return {
    today: {
      budgetMs: budget,
      usedMs: used,
      offered: places.map((p) => p.prompt),
      byDeck: byDeck(places),
      minutesLeft: Math.ceil(left / 60_000),
      catchingUpDays,
      niceWaiting,
      holidayUntil: null,
      early: [],
      plans: plans.sort((a, b) => compareText(a.deck, b.deck)),
    },
    places,
  };
}

// When the session began and how many it has given: no place in the day's
// order, as a near deck's rank moves when an assessment or a nice mark changes.
const CURSOR = /^t\.(-?\d+)\.(\d+)$/;

/**
 * A page of Flip with a daily time: today's offer in `query`'s scope, in
 * the day's order, read again as of the session's start on each page.
 * `prompt` builds a page's prompt.
 */
export function todayPage(
  source: TodaySource,
  query: StudyQuery,
  after: string | null,
  limit: number,
  now: number,
  prompt: (p: PromptRef) => StudyPrompt,
): StudyPage {
  if (!Number.isInteger(limit) || limit < 1 || limit > MAX_PAGE) throw badInput(`a page holds 1 to ${String(MAX_PAGE)} prompts`);
  if (query.cards !== null && (!Number.isInteger(query.cards) || query.cards < 1)) throw badInput("a session asks 1 card or more");
  let cursor: { start: number; given: number } | null = null;
  if (after !== null) {
    const m = CURSOR.exec(after);
    if (!m) throw badInput("that study position is not one a page gave");
    cursor = { start: Number(m[1]), given: Number(m[2]) };
  }
  // What the session was given is left out, as what was answered since it
  // began is; without it a later page would give the same prompts again.
  const holding = new Set((query.holding ?? []).map((p) => `${p.card}/${p.key}`));
  if (cursor !== null && holding.size < cursor.given) {
    throw badInput("a later page of today's offer needs every prompt the session was given");
  }
  const start = cursor?.start ?? now;
  const given = cursor?.given ?? 0;
  const room = Math.max(0, (query.cards ?? Number.MAX_SAFE_INTEGER) - given);
  const found = offer(source, query.day, start);
  const places = query.ask === "early" ? found.early : found.places;
  const scope = query.scope;
  const rest = places.filter((p) => (scope.kind === "all" || p.deck === scope.deck) && !holding.has(`${p.prompt.card}/${p.prompt.key}`));
  const total = Math.min(rest.length, room);
  const take = Math.min(limit, total);
  const next = take > 0 && take < rest.length && take < room ? ["t", start, given + take].join(".") : null;
  return { prompts: rest.slice(0, take).map((p) => prompt(p.prompt)), next, total };
}
