// SPDX-License-Identifier: AGPL-3.0-or-later
// Today's view by the core's rules (`store/today.rs`), over `FakeCore`'s
// made-up rows. With no daily time: everything due, then the day's new
// cards. With one: current topics get their share of the day (half, or
// three quarters while an assessment within days has must-learn cards
// unseen), older cards the rest, must-learn first on each side, each prompt
// costing the time recent answers took.
import { CoreError, MAX_PAGE, type DeckPlan, type PromptRef, type StudyPage, type StudyPrompt, type StudyQuery, type Today, type Workload } from "./api";
import { catchingUp, dueCost, MOST_DAYS, recallAt, type Asked, type Costs, type NearEnd } from "./fake-catching-up";
import { counted, localDay, startOfDay, type ZonedDay } from "./zoned";

const DAY_MS = 86_400_000;
const NOT_NEAR = 63;
const NICE = 64;
const OLDER = 128;
/**
 * An assessment's last days' extra prompts take a group of their own after every current one, due or new, must-learn or nice, so they have only the time the day's other current work leaves. They never count as waiting.
 * Its own bit, above the others, puts it after every current group; neither `NICE` nor `OLDER` is set, and its rank is `NOT_NEAR`, so no test of a bit reads it as nice, older or near.
 */
const AHEAD = 0x100 | NOT_NEAR;
/** Each answer counts as 2 s at least. */
const SHORTEST_MS = 2_000;
/**
 * An answer is distracted (decision 108) when it is over a minute and over five times the usual answer: left out of
 * the mean, and counted as a usual answer in the day's time used. Slow but real answers count in full.
 */
const DISTRACTED_OVER_MS = 60_000;
const DISTRACTED_OVER_USUAL = 5;
/** A guessed Again time is a minute at most: a scaled guess shouldn't price an answer past where the distracted rule starts. */
const GUESSED_AGAIN_MOST_MS = 60_000;

/** An answer's time, 2 s at least. */
function flooredMs(durationMs: number): number {
  return Math.max(SHORTEST_MS, durationMs);
}

/** Whether an answer of `ms` is distracted, beside a usual answer of `usual`. */
function distracted(ms: number, usual: number): boolean {
  return ms > DISTRACTED_OVER_MS && ms > DISTRACTED_OVER_USUAL * usual;
}
/** Seen prompts: the last 500 answers, once there are 50; 10 s until then. */
const SEEN = { last: 500, enough: 50, default: 10_000 };
/** New prompts: the last 100 first answers, once there are 20; 25 s until then. */
const NEW = { last: 100, enough: 20, default: 25_000 };
/** Again answers: those among the seen prompts' last 500, once there are 20. */
const AGAIN_ENOUGH = 20;
/**
 * Until then, an Again answer takes the remembered answers' time scaled by how much longer Again answers to
 * reviews take than Good ones in the FSRS simulator's default costs (fsrs-rs 7.0.0): 19.38 s against 12.38 s,
 * a minute at most.
 */
const AGAIN_OVER_GOOD = [1938, 1238] as const;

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
  /** Its last answer (ms), and how many answers it has had. */
  last: number | null;
  reps: number;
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
  again: boolean;
  /** Not undone. */
  live: boolean;
  /** Its prompt's deck, or `null` if its card is gone. */
  deck: string | null;
  /** Its prompt was answered before the made-up library began, so none of its answers here is its first. */
  seeded?: boolean;
}

export interface TodaySource {
  prompts: readonly TodayPrompt[];
  answers: readonly TodayAnswer[];
  /** Each live deck's assessment dates, sorted: its own, or else its nearest dated parent's. */
  assessments: ReadonlyMap<string, readonly string[]>;
  /** Whether `deck` is `top` or a deck inside it; without it, only `top` itself. */
  inside?: (deck: string, top: string) => boolean;
  /** Cards first answered today. */
  begun: ReadonlySet<string>;
  workload: Workload;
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

/** The offered cards asked only for new prompts; one with a prompt due counts as due. */
function newCardsOffered(places: readonly Offered[]): number {
  const due = new Set(places.filter((o) => !o.at.isNew).map((o) => o.prompt.card));
  return new Set(places.filter((o) => o.at.isNew && !due.has(o.prompt.card)).map((o) => o.prompt.card)).size;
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

type Rule = { last: number; enough: number; default: number };

/** A set of answers' mean time and its usual answer, which judges them distracted, and whether enough answers measured it. */
type AnswerSet = { mean: number; usual: number; measured: boolean };

/** The least and most weight everyone's answers in a set carry beside a deck's own, counted as answers, as the core holds it (decision 110). */
const DECK_PRIOR = [5, 500] as const;

/** Decks with at least this many answers in a set tell how much decks differ; with fewer than two, every deck takes everyone's. */
const DECK_ENOUGH = 5;

/** The usual answer among the newest `last` of `times`, newest first: the middle one (the lower of two), or the default with fewer than `enough`. */
function usual(times: number[], rule: Rule): number {
  const recent = times.slice(0, rule.last).map(flooredMs);
  if (recent.length === 0 || recent.length < rule.enough) return rule.default;
  return recent.sort((a, b) => a - b)[Math.floor((recent.length - 1) / 2)] ?? rule.default;
}

/**
 * The mean of the newest `last` of `times` but distracted ones, rounded down, or the default with fewer than `enough`.
 * Distracted answers still count toward `enough`, so one stray answer can't send pricing back to the default.
 */
function estimate(times: number[], rule: Rule): number {
  const recent = times.slice(0, rule.last).map(flooredMs);
  if (recent.length === 0 || recent.length < rule.enough) return rule.default;
  const judge = usual(times, rule);
  const kept = recent.filter((t) => !distracted(t, judge));
  return Math.floor(kept.reduce((sum, t) => sum + t, 0) / Math.max(1, kept.length));
}

/** Live answers, newest first, and whether an answer is its prompt's first. */
function liveAnswers(answers: readonly TodayAnswer[]): { live: TodayAnswer[]; first: (a: TodayAnswer) => boolean } {
  const live = answers.filter((a) => a.live).sort((a, b) => b.at - a.at);
  const firstAt = new Map<string, number>();
  for (const a of live) {
    const key = `${a.card}/${a.key}`;
    firstAt.set(key, Math.min(firstAt.get(key) ?? Infinity, a.at));
  }
  return { live, first: (a) => !a.seeded && firstAt.get(`${a.card}/${a.key}`) === a.at };
}

/** A set measured on its own: its usual answer and mean, or the default for each with fewer than `enough`. */
function setOf(times: number[], rule: Rule): AnswerSet {
  const n = Math.min(times.length, rule.last);
  return { mean: estimate(times, rule), usual: usual(times, rule), measured: n > 0 && n >= rule.enough };
}

/**
 * A deck's share of a set, `all` being everyone's, as the core blends it: its usual answer the middle one of its
 * own and `prior` at everyone's usual, its mean that of its answers but distracted ones, weighted n / (n + prior).
 * Until everyone's set is measured, its default stands for every deck too.
 */
function blended(times: number[], all: AnswerSet, prior: number): AnswerSet {
  const own = times.map(flooredMs);
  const n = own.length;
  if (n === 0 || !all.measured) return all;
  const judge = middleWith([...own].sort((a, b) => a - b), all.usual, prior);
  const kept = own.filter((t) => !distracted(t, judge));
  if (kept.length === 0) return { mean: all.mean, usual: judge, measured: true };
  const sum = kept.reduce((s, t) => s + t, 0);
  return { mean: Math.floor((Math.floor((n * sum) / kept.length) + prior * all.mean) / (n + prior)), usual: judge, measured: true };
}

/** The middle answer (the lower of two) of `own`, sorted, with `k` more at `at` among them. */
function middleWith(own: readonly number[], at: number, k: number): number {
  const middle = Math.floor((own.length + k - 1) / 2);
  const below = own.filter((t) => t < at).length;
  const upto = own.filter((t) => t <= at).length;
  if (middle < below) return own[middle] ?? at;
  if (middle < upto + k) return at;
  return own[middle - k] ?? at;
}

/**
 * The weight everyone's answers in a set carry beside each deck's own, as the core measures it (credibility
 * weighting): how much a deck's answers vary about its own mean (pooled over decks with two answers or more, those
 * distracted by the deck's middle answer left out), over how much decks really differ (the variance of their means
 * less the part their own spread gives alone), held to 5 to 500. `null` with fewer than two decks of five answers.
 */
function deckPrior(decks: readonly number[][]): number | null {
  const [least, most] = DECK_PRIOR;
  const means: number[] = [];
  let inverseCounts = 0;
  let squares = 0;
  let freedom = 0;
  let enough = 0;
  for (const raw of decks) {
    const times = raw.map(flooredMs);
    if (times.length === 0) continue;
    const middle = [...times].sort((a, b) => a - b)[Math.floor((times.length - 1) / 2)] ?? 0;
    const kept = times.filter((t) => !distracted(t, middle));
    if (kept.length < 2) continue;
    if (kept.length >= DECK_ENOUGH) enough += 1;
    const count = kept.length;
    const mean = kept.reduce((s, t) => s + t, 0) / count;
    squares += kept.reduce((s, t) => s + (t - mean) * (t - mean), 0);
    freedom += count - 1;
    inverseCounts += 1 / count;
    means.push(mean);
  }
  if (enough < 2) return null;
  const within = squares / freedom;
  const grand = means.reduce((s, m) => s + m, 0) / means.length;
  const between = means.reduce((s, m) => s + (m - grand) * (m - grand), 0) / (means.length - 1) - (within * inverseCounts) / means.length;
  if (between <= 0) return most;
  return Math.min(most, Math.max(least, Math.round(within / between)));
}

/** Seen and new prompts' times, the remembered and Again answers' and the usual answers that judge distracted ones. */
export interface AnswerTimes {
  seenMs: number;
  newMs: number;
  rememberedMs: number;
  againMs: number;
  usual: { seenMs: number; newMs: number };
}

/** Answer times overall and each deck's: its own recent answers blended with everyone's. */
export interface DeckTimes {
  overall: AnswerTimes;
  /** A deck's times: everyone's for a deck with no recent answers. */
  of: (deck: string | null) => AnswerTimes;
  /** Everyone's times and every deck's. */
  all: AnswerTimes[];
}

/**
 * A remembered answer's time from the seen mean, with `remembered` and `again` answers among the seen ones: the
 * mean is r R + (1 - r) R 19.38 / 12.38, Again answers taking FSRS's time beside a Good's, solved for R.
 */
function rememberedFrom(seenMs: number, remembered: number, again: number): number {
  const [againOver, good] = AGAIN_OVER_GOOD;
  const weighed = remembered * good + again * againOver;
  return weighed > 0 ? Math.floor((seenMs * (remembered + again) * good) / weighed) : seenMs;
}

/** The seen, remembered, Again and new sets of `seen` answers and `fresh` first answers' times. */
function setsOf(seen: readonly TodayAnswer[], fresh: number[]): AnswerSet[] {
  const seenSet = setOf(seen.map((a) => a.durationMs), SEEN);
  // A remembered prompt's time leaves Again answers out: the seen mean holds them, so pricing the remembered share at it would count their extra time twice.
  // Until enough are remembered, the seen mean with the Again share taken out stands for them, once it is measured.
  const kept = seen.filter((a) => !a.again).map((a) => a.durationMs);
  const fallback = seenSet.measured ? rememberedFrom(seenSet.mean, kept.length, seen.length - kept.length) : seenSet.mean;
  const remembered = setOf(kept, { ...SEEN, default: fallback });
  // The Again answers' mean, for the share of each due prompt's answers expected forgotten.
  const again = setOf(seen.filter((a) => a.again).map((a) => a.durationMs), {
    last: SEEN.last,
    enough: AGAIN_ENOUGH,
    default: Math.min(GUESSED_AGAIN_MOST_MS, Math.floor((remembered.mean * AGAIN_OVER_GOOD[0]) / AGAIN_OVER_GOOD[1])),
  });
  return [seenSet, remembered, again, setOf(fresh, NEW)];
}

function timesOf(sets: AnswerSet[]): AnswerTimes {
  const [seen, remembered, again, fresh] = sets.map((s) => s ?? { mean: 0, usual: 0, measured: false }) as [AnswerSet, AnswerSet, AnswerSet, AnswerSet];
  return { seenMs: seen.mean, newMs: fresh.mean, rememberedMs: remembered.mean, againMs: again.mean, usual: { seenMs: seen.usual, newMs: fresh.usual } };
}

/** Answer times from recent answers not undone, overall and each deck's, as the core reads them in one pass. */
export function deckTimes(answers: readonly TodayAnswer[]): DeckTimes {
  const { live, first } = liveAnswers(answers);
  // Each set judges its own answers distracted: the seen, remembered, Again and new sets.
  const seen = live.filter((a) => !first(a)).slice(0, SEEN.last);
  const fresh = live.filter(first).slice(0, NEW.last);
  const all = setsOf(seen, fresh.map((a) => a.durationMs));
  // Each deck's seen, remembered, Again and new answers, decks in the core's order.
  const mine = new Map<string, [number[], number[], number[], number[]]>();
  const of = (deck: string) => {
    const found = mine.get(deck) ?? [[], [], [], []];
    mine.set(deck, found);
    return found;
  };
  for (const a of seen) {
    if (a.deck === null) continue;
    const sets = of(a.deck);
    sets[0].push(a.durationMs);
    sets[a.again ? 2 : 1].push(a.durationMs);
  }
  for (const a of fresh) if (a.deck !== null) of(a.deck)[3].push(a.durationMs);
  const ordered = [...mine].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const priors = [0, 1, 2, 3].map((i) => deckPrior(ordered.map(([, sets]) => sets[i] ?? [])));
  const overall = timesOf(all);
  const decks = new Map(
    ordered.map(([deck, own]) => {
      const sets = own.map((times, i) => {
        const everyone = all[i] ?? { mean: 0, usual: 0, measured: false };
        const prior = priors[i] ?? null;
        return prior === null ? everyone : blended(times, everyone, prior);
      });
      return [deck, timesOf(sets)];
    }),
  );
  return { overall, of: (deck) => (deck === null ? undefined : decks.get(deck)) ?? overall, all: [overall, ...decks.values()] };
}

/** Seen and new prompts' times: means of recent answers not undone. */
export function answerTimes(answers: readonly TodayAnswer[]): AnswerTimes {
  return deckTimes(answers).overall;
}

/** What an answer counts in the day's time used: its own time, 2 s at least, or its deck's usual answer of its kind (seen, or first) if distracted. */
function usedCounter(answers: readonly TodayAnswer[]): (a: TodayAnswer) => number {
  const { first } = liveAnswers(answers);
  const times = deckTimes(answers);
  return (a) => {
    const ms = flooredMs(a.durationMs);
    const judge = times.of(a.deck).usual;
    const usual = first(a) ? judge.newMs : judge.seenMs;
    return distracted(ms, usual) ? usual : ms;
  };
}

/** A set of times as prices: never under 1 ms. */
function costsOf(times: AnswerTimes): Costs {
  return { seen: Math.max(1, times.rememberedMs), again: Math.max(1, times.againMs), new: Math.max(1, times.newMs) };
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
function early(source: TodaySource, day: ZonedDay, taken: readonly Offered[], since: number): Offered[] {
  const next = holidayRuns(source.workload).find(([from]) => from > day.localDay);
  if (!next) return [];
  const ahead = next[0] - day.localDay;
  if (ahead > source.workload.earlyDays) return [];
  // From the holiday's first midnight up to the one after its last day.
  const start = startOfDay(day.zone, next[0]);
  const end = startOfDay(day.zone, next[1] + 1);
  const given = new Set(taken.map((o) => `${o.prompt.card}/${o.prompt.key}`));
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

/** What a read of the day works out, as the core's `Read` (decision 107): the offer and Home's counts, or the catching-up estimate, read on its own after them. */
export type Read = "offer" | "catchingUp";

/** What the day offers, with each prompt's place, for prompts due by `dueBy`; with `catchingUp`, the estimate instead of the early list. */
export function offer(source: TodaySource, day: ZonedDay, dueBy: number, read: Read = "offer"): { today: Today; places: Offered[]; early: Offered[]; catchingUpDays: number | null } {
  const end = holidayEnd(source.workload, day.localDay);
  if (end !== null) {
    const limited = source.workload.dailyMinutes !== null;
    const countUsed = usedCounter(source.answers);
    const used = source.answers.filter((a) => a.live && a.at >= day.start && a.at < day.end).reduce((s, a) => s + countUsed(a), 0);
    const today: Today = { day: counted(day), budgetMs: limited ? 0 : null, usedMs: used, offered: [], byDeck: [], offeredNewCards: 0, minutesLeft: limited ? 0 : null, dueLeftOut: false, niceWaiting: 0, holidayUntil: end, early: [], plans: [] };
    return { today, places: [], early: [], catchingUpDays: null };
  }
  const found = offerOn(source, day, dueBy, read);
  if (read === "catchingUp") return { ...found, early: [] };
  const listed = early(source, day, found.places, dueBy);
  found.today.early = listed.map((o) => o.prompt);
  return { ...found, early: listed };
}

function offerOn(source: TodaySource, day: ZonedDay, dueBy: number, read: Read): { today: Today; places: Offered[]; catchingUpDays: number | null } {
  const { workload } = source;
  const prompts = source.prompts;
  const isDue = (p: TodayPrompt) => p.due !== null && p.due <= dueBy;
  if (workload.dailyMinutes === null) {
    const due = prompts.filter(isDue).map((p) => offered(p, 0));
    const left = Math.max(0, workload.newPerDay - source.begun.size);
    const others = [...new Set(prompts.filter((p) => p.due === null && !source.begun.has(p.card)).map((p) => p.card))].sort(compareText).slice(0, left);
    const allowed = new Set([...source.begun, ...others]);
    const fresh = prompts.filter((p) => p.due === null && allowed.has(p.card)).map((p) => offered(p, 0));
    const places = [...due, ...fresh].sort((a, b) => compare(a.at, b.at));
    const countUsed = usedCounter(source.answers);
    const used = source.answers.filter((a) => a.live && a.at >= day.start && a.at < day.end).reduce((s, a) => s + countUsed(a), 0);
    return {
      today: { day: counted(day), budgetMs: null, usedMs: used, offered: places.map((p) => p.prompt), byDeck: byDeck(places), offeredNewCards: newCardsOffered(places), minutesLeft: null, dueLeftOut: false, niceWaiting: 0, holidayUntil: null, early: [], plans: [] },
      places,
      catchingUpDays: null,
    };
  }
  const budget = dayBudget(workload, day.localDay) ?? 0;
  const times = deckTimes(source.answers);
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
  // Cards added since this many days' midnight are current.
  const cut = startOfDay(day.zone, day.localDay - workload.currentDays);
  const byPrompt = new Map(prompts.map((p) => [`${p.card}/${p.key}`, p]));
  const isCurrent = (p: TodayPrompt) => p.added >= cut || coming.has(p.deck);
  const countUsed = usedCounter(source.answers);
  let usedCurrent = 0;
  let usedOlder = 0;
  for (const a of source.answers) {
    if (!a.live || a.at < day.start || a.at >= day.end) continue;
    const p = byPrompt.get(`${a.card}/${a.key}`);
    if (p && isCurrent(p)) usedCurrent += countUsed(a);
    else usedOlder += countUsed(a);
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
      return at !== undefined && at >= day.start && at < day.end;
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
      if (unseen > 0 && last >= 0) plans.push({ deck, newPrompts: unseen + begun, until: dateOf(day.localDay + last), minutesADay: Math.ceil((fullDay * times.of(deck).newMs) / 60_000) });
      continue;
    }
    newToday.set(deck, unseen);
    const dateMs = startOfDay(day.zone, dayOf(next));
    for (const p of mine) {
      const last = lastAt.get(`${p.card}/${p.key}`);
      if (p.due === null || p.due <= dueBy || last === undefined || last >= day.start) continue;
      if (workload.finalCards === "likely_forget" && p.due > dateMs) continue;
      extras.push({ at: { group: AHEAD, isNew: false, sort: p.due, card: p.card, ord: p.ord }, prompt: { card: p.card, key: p.key }, deck });
    }
  }
  const extra = new Set(extras.map((o) => `${o.prompt.card}/${o.prompt.key}`));
  const isExtra = (o: Offered) => extra.has(`${o.prompt.card}/${o.prompt.key}`);
  const share = near.size > 0 ? 75 : workload.currentShare;
  const all: Offered[] = [...extras];
  const older: Offered[] = [];
  for (const p of asked) {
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
  const costs = costsOf(times.overall);
  // Each prompt is priced by its deck's times, a due one by its chance of recall now, as the estimate prices it.
  const cost = (o: Offered) => {
    const costs = costsOf(times.of(o.deck));
    if (o.at.isNew) return costs.new;
    const p = byPrompt.get(`${o.prompt.card}/${o.prompt.key}`);
    return Math.round(dueCost(costs, 1 - (p ? recallAt(p, dueBy) : 1)));
  };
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
  const dueAll = prompts.filter(isDue).length;
  let catchingUpDays: number | null = null;
  const dueLeftOut = dueAll > dueOffered;
  if (dueLeftOut && read === "catchingUp") {
    // What waits is counted by group and kind, keyed `group * 2 + (new ? 1 :
    // 0)` so the keys sort in the day's order, and the days counted as the
    // core counts them (`fake-catching-up.ts`). A spread's own unseen
    // prompts aren't waiting: each day its share for that day joins what
    // waits, must-learn then nice, and once its days are over all it has left.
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
    const asked = (o: Offered): Asked => {
      const p = byPrompt.get(`${o.prompt.card}/${o.prompt.key}`);
      return { group: o.at.group, isNew: o.at.isNew, key: `${o.prompt.card}/${o.prompt.key}`, due: p?.due ?? null, last: p?.last ?? null, reps: p?.reps ?? 0 };
    };
    // Due prompts are read up to what the time left holds in the quickest deck, as the core reads them.
    const leastDue = Math.min(...times.all.map((t) => Math.min(costsOf(t).seen, costsOf(t).again)));
    const limit = Math.floor(Math.max(0, budget - used) / Math.max(leastDue, SHORTEST_MS)) + 1;
    const read: Asked[] = [];
    const readOf = new Map<number, number>();
    for (const o of [...current, ...older]) {
      if (o.at.isNew || isExtra(o)) continue;
      const n = readOf.get(o.at.group) ?? 0;
      readOf.set(o.at.group, n + 1);
      if (n < limit) read.push(asked(o));
    }
    // Each near deck is near until the first day none of its dates is within the near days; from then the offer
    // gives its prompts the current group while another date is coming, else current or older by when they were added.
    const nearUntil = new Map<string, { day: number; coming: boolean }>();
    for (const deck of near.keys()) {
      const dates = source.assessments.get(deck) ?? [];
      let n = 1;
      while (n < MOST_DAYS && dates.some((d) => d >= dateOf(day.localDay + n) && d <= dateOf(day.localDay + n + workload.nearDays))) n += 1;
      nearUntil.set(deck, { day: n, coming: dates.some((d) => d >= dateOf(day.localDay + n)) });
    }
    const afterNear = (p: TodayPrompt) => {
      const until = nearUntil.get(p.deck);
      if (!until) return undefined;
      return { day: until.day, group: (until.coming || p.added >= cut ? NOT_NEAR : OLDER) | (p.nice ? NICE : 0) };
    };
    // By near rank (decks past the last share it): the latest end, and by key the prompts that could be asked and
    // those of them that stay current then.
    const byRank = new Map<number, { day: number; coming: boolean; counts: Map<number, [number, number]> }>();
    for (const [deck, until] of nearUntil) {
      const rank = near.get(deck) ?? NOT_NEAR;
      const found = byRank.get(rank) ?? { day: 0, coming: true, counts: new Map<number, [number, number]>() };
      found.day = Math.max(found.day, until.day);
      found.coming &&= until.coming;
      for (const p of prompts) {
        if (p.deck !== deck || !(isDue(p) || p.due === null)) continue;
        const key = (rank | (p.nice ? NICE : 0)) * 2 + (p.due === null ? 1 : 0);
        const [all, stay] = found.counts.get(key) ?? [0, 0];
        found.counts.set(key, [all + 1, stay + (until.coming || p.added >= cut ? 1 : 0)]);
      }
      byRank.set(rank, found);
    }
    const nearEnds = new Map<number, NearEnd>();
    for (const [rank, { day: endDay, coming: allComing, counts }] of byRank) {
      // A key with none of the rank's prompts (what comes back to a deck with no due prompts) takes the rank's share.
      let [rankAll, rankStay] = [0, 0];
      for (const [all, stay] of counts.values()) [rankAll, rankStay] = [rankAll + all, rankStay + stay];
      const current = new Map<number, number>();
      for (const nice of [0, NICE]) {
        for (const isNew of [0, 1]) {
          const key = (rank | nice) * 2 + isNew;
          const [all, stay] = counts.get(key) ?? [rankAll, rankStay];
          current.set(key, all > 0 ? stay / all : allComing ? 1 : 0);
        }
      }
      nearEnds.set(rank, { day: endDay, current });
    }
    const later = prompts.flatMap((p) => {
      if (p.due === null || p.due <= dueBy) return [];
      const nice = p.nice ? NICE : 0;
      const group = (near.get(p.deck) ?? (isCurrent(p) ? NOT_NEAR : OLDER)) | nice;
      const after = afterNear(p);
      return [{ due: p.due, last: p.last, reps: p.reps, group, card: p.card, ord: p.ord, ...(after ? { after } : {}) }];
    });
    // Current new prompts outside the coming decks wait after today's offer, which takes the longest added first; each leaves current on the day its added day passes the cut, counted in the zone's days, which a clock change makes 23 or 25 hours.
    const ageing: [number[], number[]] = [[], []];
    const cutDay = day.localDay - workload.currentDays;
    for (const p of prompts) {
      if (p.due !== null || p.added < cut || coming.has(p.deck)) continue;
      const mark = p.nice ? 1 : 0;
      const n = localDay(day.zone, p.added) - cutDay + 1;
      const byDay = ageing[mark];
      while (byDay.length <= n) byDay.push(0);
      byDay[n] = (byDay[n] ?? 0) + 1;
    }
    for (const o of places) {
      if (!o.at.isNew || (o.at.group & OLDER) !== 0 || coming.has(o.deck)) continue;
      const byDay = ageing[(o.at.group & NICE) !== 0 ? 1 : 0];
      const d = byDay.findIndex((n) => n > 0);
      if (d >= 0) byDay[d] = (byDay[d] ?? 0) - 1;
    }
    // The current new prompts today's offer leaves out, by deck, for pricing what waits.
    const newWaiting = new Map<string, number>();
    for (const p of prompts) if (p.due === null && isCurrent(p)) newWaiting.set(p.deck, (newWaiting.get(p.deck) ?? 0) + 1);
    for (const o of places) {
      const n = newWaiting.get(o.deck);
      if (o.at.isNew && (o.at.group & OLDER) === 0 && n !== undefined) newWaiting.set(o.deck, Math.max(0, n - 1));
    }
    catchingUpDays = catchingUp({
      left,
      read,
      offered: places.filter((o) => !isExtra(o)).map(asked),
      due: prompts.flatMap((p) => (p.due !== null && isDue(p) ? [{ due: p.due, last: p.last, reps: p.reps, card: p.card, ord: p.ord, deck: p.deck }] : [])),
      later,
      day,
      dueBy,
      budget: (n) => dayBudget(workload, day.localDay + n) ?? 0,
      costs,
      costsOf: (deck) => costsOf(times.of(deck)),
      newWaiting,
      ageing,
      ownShare: workload.currentShare,
      nearEnds,
      arrive: (n, dayMs, joining) => {
        for (const a of ahead.values()) {
          const k = n < a.days ? Math.min(a.share(dayMs), a.must + a.nice) : a.must + a.nice;
          const must = Math.min(k, a.must);
          const nice = Math.min(k - must, a.nice);
          if (must > 0) joining.set(a.mustKey, (joining.get(a.mustKey) ?? 0) + must);
          if (nice > 0) joining.set(a.niceKey, (joining.get(a.niceKey) ?? 0) + nice);
          a.must -= must;
          a.nice -= nice;
        }
      },
    });
  }
  // Home counts cards (decision 83): a card waits while any of its nice prompts is left out.
  const offeredKeys = new Set(places.map((p) => `${p.prompt.card}/${p.prompt.key}`));
  const niceWaiting = new Set(prompts.filter((p) => p.nice && (isDue(p) || p.due === null) && !offeredKeys.has(`${p.card}/${p.key}`)).map((p) => p.card)).size;
  const left = Math.max(0, budget - used);
  return {
    today: {
      day: counted(day),
      budgetMs: budget,
      usedMs: used,
      offered: places.map((p) => p.prompt),
      byDeck: byDeck(places),
      offeredNewCards: newCardsOffered(places),
      minutesLeft: Math.ceil(left / 60_000),
      dueLeftOut,
      niceWaiting,
      holidayUntil: null,
      early: [],
      plans: plans.sort((a, b) => compareText(a.deck, b.deck)),
    },
    places,
    catchingUpDays,
  };
}

// When the session began and how many it has given: no place in the day's
// order, as a near deck's rank moves when an assessment or a nice mark changes.
const CURSOR = /^t\.(-?\d+)\.(\d+)$/;

/**
 * A page of Flip with a daily time: today's offer in `query`'s scope on
 * `day`, in the day's order, read again as of the session's start on each
 * page. `prompt` builds a page's prompt.
 */
export function todayPage(
  source: TodaySource,
  query: StudyQuery,
  day: ZonedDay,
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
  const found = offer(source, day, start);
  const places = query.ask === "early" ? found.early : found.places;
  const scope = query.scope;
  const inside = source.inside ?? ((deck: string, top: string) => deck === top);
  const rest = places.filter((p) => (scope.kind === "all" || inside(p.deck, scope.deck)) && !holding.has(`${p.prompt.card}/${p.prompt.key}`));
  const total = Math.min(rest.length, room);
  const take = Math.min(limit, total);
  const next = take > 0 && take < rest.length && take < room ? ["t", start, given + take].join(".") : null;
  return { prompts: rest.slice(0, take).map((p) => prompt(p.prompt)), next, total };
}
