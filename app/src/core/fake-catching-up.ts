// SPDX-License-Identifier: AGPL-3.0-or-later
// Catching up by the core's rules (`store/catching_up.rs`), over the made-up
// library's own schedule. The days until the due work today leaves is done,
// each later day shared as the offer shares one. Each prompt answered on the
// way comes back as the schedule would bring it back, counted by its chance
// of being recalled (decision 102): with that chance on a Good's day,
// otherwise on an Again's (the next day at the soonest). The share expected
// forgotten takes the Again answers' time, as the offer prices it. Prompts
// not yet due join on the day they fall due. Counts here may be part
// prompts. The last day is the first whose offer holds all that is due.
//
// The made-up schedule has fixed intervals, so its memory is how many times
// a prompt was answered and its last interval, and its chance of recall is
// its own: 0.9 when due, falling slowly the longer it waits, much as the
// core's scheduler predicts (an interval counting a day at the least), and 1
// for a first answer.
import { startOfDay, type ZonedDay } from "./zoned";

const DAY_MS = 86_400_000;
const NOT_NEAR = 63;
const NICE = 64;
const OLDER = 128;
/** The last days' extra prompts' group: never waiting, never asked about. */
const AHEAD = 0x100 | NOT_NEAR;

/** How far each grade puts a prompt off, before doubling for each answer it has had (Again never doubles). */
export const INTERVAL_MS = { again: 10 * 60_000, hard: DAY_MS, good: 3 * DAY_MS, easy: 8 * DAY_MS } as const;

/** Every day's estimate stops counting here, a year ahead. */
export const MOST_DAYS = 366;
/** The most due prompts of one group asked about. */
const SAMPLE = 8;
/** The most due prompts asked about in all; later groups take all those asked about together. */
const MOST_SAMPLED = 4 * SAMPLE;
/** The most times one estimate works out what an answer leads to. */
const MOST_STEPS = 400;
/** Under half a prompt waiting counts as none. */
const HALF = 0.5;
/** A count too small to follow. */
const NONE = 1e-9;
/** The days the first read of what falls due covers; each read after covers twice the days read so far. */
const FIRST_STRETCH = 8;
/** From this many days on, what falls due is counted a week at a time, spread evenly over the week's days. */
const WEEKLY_FROM = 32;

/** How slowly recall falls past due: 0.85 at five intervals, 0.82 at ten, near what the core's scheduler gives a card answered once. */
const FORGETTING = 0.27;

/** A prompt's memory in the made-up schedule: answers so far and its last interval. */
export interface Memory {
  reps: number;
  intervalMs: number;
}

/** A prompt as the estimate reads it. */
export interface Asked {
  group: number;
  isNew: boolean;
  key: string;
  due: number | null;
  last: number | null;
  reps: number;
}

function memoryOf(p: { due: number | null; last: number | null; reps: number }): Memory | null {
  return p.due === null || p.last === null ? null : { reps: p.reps, intervalMs: p.due - p.last };
}

function recall(memory: Memory | null, elapsedMs: number): number {
  if (memory === null) return 1;
  return 0.9 ** ((Math.max(0, elapsedMs) / Math.max(memory.intervalMs, DAY_MS)) ** FORGETTING);
}

/** What answers take (ms): a seen prompt's, an Again answer's and a new prompt's. */
export interface Costs {
  seen: number;
  again: number;
  new: number;
}

/** A due prompt's answer, `forgotten` (0 to 1) of which is expected forgotten: the seen time, and the Again time for that share. Today's offer and the estimate both price answers so. */
export function dueCost(costs: Costs, forgotten: number): number {
  return costs.seen + Math.min(1, Math.max(0, forgotten)) * (costs.again - costs.seen);
}

/** A prompt's chance of recall at `at`: 1 for one never answered. */
export function recallAt(p: { due: number | null; last: number | null; reps: number }, at: number): number {
  const memory = memoryOf(p);
  return memory && p.last !== null ? recall(memory, at - p.last) : 1;
}

/** The days until an interval's prompt comes back: the next day at the soonest. */
function daysAfter(intervalMs: number): number {
  return Math.min(MOST_DAYS, Math.max(1, Math.round(intervalMs / DAY_MS)));
}

/** A number's half power of two, rounded. */
function band(x: number): number {
  return Math.round(Math.log2(Math.max(x, 1e-3)) * 2);
}

interface Back {
  after: number;
  node: number;
  share: number;
}

interface Next {
  recall: number;
  good: [number, number] | null;
  again: [number, number] | null;
}

function backOf(next: Next, chance: number, of: number): Back[] {
  const found: Back[] = [];
  for (const [to, share] of [
    [next.good, chance],
    [next.again, 1 - chance],
  ] as const) {
    if (to && share * of > NONE) found.push({ after: to[0], node: to[1], share: share * of });
  }
  return found;
}

/** The memories the estimate follows, and what an answer to each leads to. */
interface At {
  memory: Memory | null;
  elapsedMs: number;
  back: Back[] | null;
  forgotten: number;
}

class Returns {
  readonly nodes: At[] = [];
  readonly #known = new Map<string, number>();
  readonly #asked = new Map<string, Next>();
  #gone: number | null = null;
  #stepsLeft = MOST_STEPS;

  gone(): number {
    if (this.#gone === null) this.#gone = this.#push({ memory: null, elapsedMs: 0, back: [], forgotten: 0 });
    return this.#gone;
  }

  unseen(): number {
    return this.#node(null, 0);
  }

  /** Prompts like `sample` (each a memory and the time since its last answer), in equal parts. */
  like(sample: readonly [Memory, number][]): number {
    if (sample.length === 0) return this.gone();
    // Made before what its answers lead to, so its prompts, waiting longest, are taken first.
    const node = this.#push({ memory: null, elapsedMs: 0, back: null, forgotten: 0 });
    const each = 1 / sample.length;
    const back: Back[] = [];
    let forgotten = 0;
    for (const [memory, elapsedMs] of sample) {
      const key = `${String(memory.reps)}/${String(daysAfter(memory.intervalMs))}/${String(band(elapsedMs / DAY_MS))}`;
      let next = this.#asked.get(key) ?? null;
      if (next === null) {
        next = this.#workOut(memory, elapsedMs);
        if (next) this.#asked.set(key, next);
      }
      const chance = recall(memory, elapsedMs);
      forgotten += (1 - chance) * each;
      if (next) back.push(...backOf(next, chance, each));
    }
    const at = this.nodes[node];
    if (at) {
      at.back = back;
      at.forgotten = forgotten;
    }
    return node;
  }

  #push(node: At): number {
    this.nodes.push(node);
    return this.nodes.length - 1;
  }

  #node(memory: Memory | null, after: number): number {
    const key = memory === null ? "new" : `${String(memory.reps)}/${String(daysAfter(memory.intervalMs))}`;
    const known = this.#known.get(key);
    if (known !== undefined) return known;
    const node = this.#push({ memory, elapsedMs: after * DAY_MS, back: null, forgotten: 0 });
    this.#known.set(key, node);
    return node;
  }

  #workOut(memory: Memory | null, elapsedMs: number): Next | null {
    if (this.#stepsLeft === 0) return null;
    this.#stepsLeft -= 1;
    const reps = (memory?.reps ?? 0) + 1;
    const to = (intervalMs: number): [number, number] | null => {
      const after = daysAfter(intervalMs);
      return after < MOST_DAYS ? [after, this.#node({ reps, intervalMs }, after)] : null;
    };
    return { recall: recall(memory, elapsedMs), good: to(INTERVAL_MS.good * 2 ** (memory?.reps ?? 0)), again: to(INTERVAL_MS.again) };
  }

  back(node: number): Back[] {
    const at = this.nodes[node];
    if (!at) return [];
    if (at.back === null) {
      const next = this.#workOut(at.memory, at.elapsedMs);
      at.back = next ? backOf(next, next.recall, 1) : [];
      at.forgotten = next ? 1 - next.recall : 0;
    }
    return at.back;
  }

  /** The share of answers to `node`'s prompts expected forgotten. */
  forgotten(node: number): number {
    this.back(node);
    return this.nodes[node]?.forgotten ?? 0;
  }
}

/** What waits of one group and kind, by node; the lowest node waits longest. */
class Pool {
  readonly by: number[] = [];
  first = 0;
  total = 0;

  add(node: number, n: number): void {
    if (n <= NONE) return;
    while (this.by.length <= node) this.by.push(0);
    this.by[node] = (this.by[node] ?? 0) + n;
    this.first = Math.min(this.first, node);
    this.total += n;
  }

  /**
   * Takes whole prompts from the front while they fit in `room` ms, each at its node's `price`, stopping at the
   * first that doesn't; part prompts are taken whole when they fit. Gives the ms taken, and whether all were.
   */
  takeWithin(group: number, room: number, price: (node: number) => number, answered: [number, number, number][]): [number, boolean] {
    let used = 0;
    while (this.first < this.by.length) {
      const n = this.by[this.first] ?? 0;
      if (n > NONE) {
        const each = Math.max(1, price(this.first));
        const k = Math.min(n, Math.max(0, Math.floor((room - used) / each)));
        if (k > 0) answered.push([group, this.first, k]);
        this.by[this.first] = n - k;
        this.total -= k;
        used += k * each;
        if (n - k > NONE) return [used, false];
      }
      this.by[this.first] = 0;
      this.first += 1;
    }
    this.total = 0;
    return [used, true];
  }

  take(group: number, n: number, answered: [number, number, number][]): void {
    let left = n;
    while (left > NONE && this.first < this.by.length) {
      const k = this.by[this.first] ?? 0;
      const t = Math.min(k, left);
      if (t > 0) answered.push([group, this.first, t]);
      this.by[this.first] = k - t;
      left -= t;
      this.total -= t;
      if (k - t <= NONE) {
        this.by[this.first] = 0;
        this.first += 1;
      }
    }
    if (this.first >= this.by.length) this.total = 0;
  }
}

/** What the day's offer leaves, and how the estimate reads the days ahead. */
export interface Start {
  /** What waits, by `group * 2 + (new ? 1 : 0)`. */
  left: Map<number, number>;
  /** The due prompts read for today, in the day's order, and today's offer. */
  read: readonly Asked[];
  offered: readonly Asked[];
  /** Prompts not yet due: each one's due time, last answer, answers so far and group. */
  later: readonly { due: number; last: number | null; reps: number; group: number; card: string; ord: number }[];
  day: ZonedDay;
  dueBy: number;
  /** The time of day `n` (today 0). */
  budget: (n: number) => number;
  costs: Costs;
  ownShare: number;
  /** Current new prompts outside the coming decks waiting after today, by mark (must-learn, nice), counted by the day ahead each leaves current on. */
  ageing: [number[], number[]];
  /** New prompts that join on day `n` with `time`, by key (a spread's). */
  arrive: (n: number, time: number, joining: Map<number, number>) => void;
}

/**
 * What falls due on each day after today, by group, with the node its answers take, read a stretch at a time as
 * the estimate reaches it, as the core reads it: each stretch twice the days read so far, counted a day each and
 * then a week each (spread evenly over the week), and answered as the few soonest from its middle on are.
 */
function fallingDue(start: Start, returns: Returns): (n: number) => [number, number, number][] {
  const { day, dueBy } = start;
  const bounds: number[] = [];
  for (let n = 0; n <= MOST_DAYS; n += 1) bounds.push(n === 1 ? dueBy + 1 : startOfDay(day.zone, day.localDay + n));
  const later = [...start.later].sort((a, b) => a.due - b.due || (a.card < b.card ? -1 : a.card > b.card ? 1 : 0) || a.ord - b.ord);
  const sample = (from: number): [Memory, number][] =>
    later
      .filter((p) => p.due >= from)
      .slice(0, SAMPLE)
      .flatMap((p): [Memory, number][] => (p.last === null ? [] : [[{ reps: p.reps, intervalMs: p.due - p.last }, p.due - p.last]]));
  const byDay = new Map<number, [number, number, number][]>();
  const read = (from: number, to: number) => {
    const middle = Math.floor((from + to) / 2);
    let asked = sample(bounds[middle] ?? Infinity);
    if (asked.length === 0) asked = sample(bounds[from] ?? Infinity);
    const node = returns.like(asked);
    for (let n = from; n < to; ) {
      const end = Math.min(to, n + (n < WEEKLY_FROM ? 1 : 7));
      const counts = new Map<number, number>();
      for (const p of later) {
        if ((bounds[n] ?? 0) <= p.due && p.due < (bounds[end] ?? -Infinity)) counts.set(p.group, (counts.get(p.group) ?? 0) + 1);
      }
      for (let d = n; d < end; d += 1) {
        const of = byDay.get(d) ?? [];
        for (const [group, k] of counts) of.push([group, node, k / (end - n)]);
        byDay.set(d, of);
      }
      n = end;
    }
  };
  let readTo = 1;
  return (n) => {
    while (n >= readTo && readTo < MOST_DAYS) {
      const to = Math.min(MOST_DAYS, Math.max(readTo * 2, FIRST_STRETCH));
      read(readTo, to);
      readTo = to;
    }
    return byDay.get(n) ?? [];
  };
}

/** The days until the due work today leaves is done, today counting as the first. */
export function catchingUp(start: Start): number {
  const returns = new Returns();
  // Each group's sample: its first due prompts read, spread through them.
  const groups = new Map<number, Asked[]>();
  for (const a of start.read) {
    if (a.isNew || a.group === AHEAD) continue;
    groups.set(a.group, [...(groups.get(a.group) ?? []), a]);
  }
  const byGroup = new Map<number, number>();
  const asked: [Memory, number][] = [];
  for (const [group, prompts] of [...groups.entries()].sort((a, b) => a[0] - b[0])) {
    const room = Math.min(SAMPLE, MOST_SAMPLED - asked.length);
    if (room <= 0) break;
    const k = Math.min(prompts.length, room);
    const sample: [Memory, number][] = [];
    for (let i = 0; i < k; i += 1) {
      const p = prompts[Math.floor((i * prompts.length) / k)];
      const memory = p ? memoryOf(p) : null;
      if (p && memory && p.last !== null) sample.push([memory, start.dueBy - p.last]);
    }
    if (sample.length > 0) {
      byGroup.set(group, returns.like(sample));
      asked.push(...sample);
    }
  }
  let all: number | null = null;
  const of = (group: number): number => {
    const found = byGroup.get(group);
    if (found !== undefined) return found;
    all ??= returns.like(asked);
    return all;
  };
  const unseen = returns.unseen();
  const coming: [number, number, number][][] = Array.from({ length: MOST_DAYS }, () => []);
  const answer = (day: number, answered: readonly [number, number, number][]) => {
    for (const [group, node, n] of answered) {
      for (const b of returns.back(node)) coming[day + b.after]?.push([group, b.node, n * b.share]);
    }
  };
  // Today's offer is answered today.
  const today = new Map<number, number>();
  for (const a of start.offered) {
    if (a.group === AHEAD) continue;
    const key = a.group * 2 + (a.isNew ? 1 : 0);
    today.set(key, (today.get(key) ?? 0) + 1);
  }
  answer(
    0,
    [...today.entries()].sort((a, b) => a[0] - b[0]).map(([key, n]): [number, number, number] => [key >> 1, key % 2 === 1 ? unseen : of(key >> 1), n]),
  );
  const falling = fallingDue(start, returns);

  const left = new Map<number, Pool>();
  const pool = (key: number): Pool => {
    let found = left.get(key);
    if (!found) {
      found = new Pool();
      left.set(key, found);
    }
    return found;
  };
  for (const [key, n] of start.left) pool(key).add(key % 2 === 1 ? unseen : of(key >> 1), n);
  const inOrder = () => [...left.entries()].sort((a, b) => a[0] - b[0]);
  const { costs } = start;
  // Each answer is priced as the offer prices it.
  const takeInOrder = (isOlder: boolean, room: number, answered: [number, number, number][]): number => {
    let used = 0;
    for (const [key, p] of inOrder()) {
      if ((((key >> 1) & OLDER) !== 0) !== isOlder || p.total <= NONE) continue;
      const isNew = key % 2 === 1;
      const [taken, all] = p.takeWithin(key >> 1, room - used, (node) => (isNew ? costs.new : dueCost(costs, returns.forgotten(node))), answered);
      used += taken;
      if (!all) break;
    }
    return used;
  };
  const dueWaits = () => inOrder().reduce((sum, [key, p]) => sum + (key % 2 === 0 ? p.total : 0), 0) >= HALF;
  /** A near deck with no must-learn card left to learn is near no more. */
  const endLearnedNear = () => {
    const learned = inOrder().filter(([key]) => {
      const rank = (key >> 1) & ~NICE;
      return rank < NOT_NEAR && (left.get(rank * 2 + 1)?.total ?? 0) <= NONE;
    });
    for (const [key, p] of learned) {
      left.delete(key);
      const to = pool((NOT_NEAR | ((key >> 1) & NICE)) * 2 + (key % 2));
      p.by.forEach((n, node) => {
        to.add(node, n);
      });
    }
  };
  // Current's new prompts are taken in card order, the longest added first, so each day's taking comes off the soonest to leave current.
  const ageing = start.ageing.map((byDay) => [...byDay]);
  const takeAgeing = (mark: number, n: number) => {
    const byDay = ageing[mark] ?? [];
    for (let d = 0; d < byDay.length && n > NONE; d += 1) {
      const k = Math.min(byDay[d] ?? 0, n);
      byDay[d] = (byDay[d] ?? 0) - k;
      n -= k;
    }
  };
  const currentNew = (): [number, number] => [left.get(NOT_NEAR * 2 + 1)?.total ?? 0, left.get((NOT_NEAR | NICE) * 2 + 1)?.total ?? 0];
  /** On day `n`, those leaving current move to older's new prompts. */
  const age = (n: number) => {
    for (const [mark, nice] of [[0, 0], [1, NICE]] as const) {
      const leaving = ageing[mark]?.[n] ?? 0;
      if (ageing[mark] && n < ageing[mark].length) ageing[mark][n] = 0;
      const current = left.get((NOT_NEAR | nice) * 2 + 1);
      const k = Math.min(leaving, current?.total ?? 0);
      if (current && k > NONE) {
        current.take(NOT_NEAR | nice, k, []);
        pool((OLDER | nice) * 2 + 1).add(unseen, k);
      }
    }
  };
  let days = 1;
  // The last day is the one whose offer leaves no due prompt out.
  while (dueWaits() && days < MOST_DAYS) {
    const dayMs = start.budget(days);
    const joining = new Map<number, number>();
    start.arrive(days, dayMs, joining);
    for (const [key, n] of joining) pool(key).add(unseen, n);
    for (const [group, node, n] of coming[days] ?? []) pool(group * 2).add(node, n);
    for (const [group, node, n] of falling(days)) pool(group * 2).add(node, n);
    age(days);
    endLearnedNear();
    const isNear = inOrder().some(([key, p]) => key >> 1 < NOT_NEAR && key % 2 === 1 && p.total > NONE);
    const share = isNear ? 75 : Math.min(100, start.ownShare);
    const currentMs = Math.floor((dayMs * share) / 100);
    const answered: [number, number, number][] = [];
    const before = currentNew();
    let used = takeInOrder(false, currentMs, answered);
    used += takeInOrder(true, dayMs - used, answered);
    used += takeInOrder(false, dayMs - used, answered);
    if (used <= 0 && dayMs > 0) {
      // A day too short for any prompt still offers one: current sorts first.
      const first = inOrder().find(([, p]) => p.total > NONE);
      if (first) first[1].take(first[0] >> 1, Math.min(1, first[1].total), answered);
    }
    // What the day took of current's new prompts comes off those that age, in their share of what waited.
    const after = currentNew();
    for (const mark of [0, 1]) {
      const taken = (before[mark] ?? 0) - (after[mark] ?? 0);
      const waited = before[mark] ?? 0;
      if (taken > NONE && waited > NONE) takeAgeing(mark, taken * Math.min(1, (ageing[mark] ?? []).reduce((a, b) => a + b, 0) / waited));
    }
    answer(days, answered);
    days += 1;
  }
  return days;
}
