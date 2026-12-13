// SPDX-License-Identifier: AGPL-3.0-or-later
// Catching up by the core's rules (`store/catching_up.rs`), over the made-up
// library's own schedule. The days until the due work waiting today is done,
// each later day shared as the offer shares one. Each prompt answered on the
// way comes back as the schedule would bring it back, counted by its chance
// of being recalled (decision 102): with that chance on a Good's day,
// otherwise on an Again's (the next day at the soonest). The share expected
// forgotten takes the Again answers' time, as the offer prices it. Prompts
// not yet due join on the day they fall due. Counts here may be part
// prompts. The work waiting today is what is due today (today's offer too)
// and what answers to it bring back; the last day is the first whose offer
// holds all of it still to answer. Other work takes the days' time in the
// offer's order, so each count carries the part of it that waited today.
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
/** The parts, in the day's order, that what waits after today's offer is answered as: each part's prompts as those asked about from it are, the first part's most overdue. */
const PARTS = 4;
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
  /** For prompts like a sample: each memory with its time since its last answer on day `from`, and what answers lead to by days waited after it. */
  like?: { sample: readonly [Memory, number][]; from: number; byWait: Map<number, [Back[], number]> };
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

  /** Prompts like `sample` (each a memory and the time since its last answer on day `from`), in equal parts, each counted at its recall on the day it is answered. */
  like(sample: readonly [Memory, number][], from: number): number {
    if (sample.length === 0) return this.gone();
    // Made before what its answers lead to, so its prompts, waiting longest, are taken first.
    return this.#push({ memory: null, elapsedMs: 0, back: null, forgotten: 0, like: { sample, from, byWait: new Map() } });
  }

  /** What answering prompts like a sample `wait` days after its day leads to, and the share forgotten. */
  #likeAfter(sample: readonly [Memory, number][], wait: number): [Back[], number] {
    const each = 1 / sample.length;
    const back: Back[] = [];
    let forgotten = 0;
    for (const [memory, sinceMs] of sample) {
      const elapsedMs = sinceMs + wait * DAY_MS;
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
    return [back, forgotten];
  }

  /** A sampled node's answers on day `day`, worked out once for each wait. */
  #likeOn(like: NonNullable<At["like"]>, day: number): [Back[], number] {
    const wait = Math.max(0, day - like.from);
    let found = like.byWait.get(wait);
    if (!found) {
      found = this.#likeAfter(like.sample, wait);
      like.byWait.set(wait, found);
    }
    return found;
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

  /** What an answer to `node`'s prompts on day `day` leads to. */
  back(node: number, day: number): Back[] {
    const at = this.nodes[node];
    if (!at) return [];
    if (at.like) return this.#likeOn(at.like, day)[0];
    if (at.back === null) {
      const next = this.#workOut(at.memory, at.elapsedMs);
      at.back = next ? backOf(next, next.recall, 1) : [];
      at.forgotten = next ? 1 - next.recall : 0;
    }
    return at.back;
  }

  /** The share of answers to `node`'s prompts on day `day` expected forgotten. */
  forgotten(node: number, day: number): number {
    const at = this.nodes[node];
    if (at?.like) return this.#likeOn(at.like, day)[1];
    this.back(node, day);
    return at?.forgotten ?? 0;
  }
}

/** Answers on one day: group, node, how many, and how many of them are the work waiting today. */
type Answered = [number, number, number, number][];

/** What waits of one group and kind, by node; the lowest node waits longest. Each node's count carries the part that is the work waiting today. */
class Pool {
  readonly by: number[] = [];
  readonly waitedBy: number[] = [];
  first = 0;
  total = 0;
  waited = 0;

  add(node: number, n: number, waited: number): void {
    if (n <= NONE) return;
    while (this.by.length <= node) {
      this.by.push(0);
      this.waitedBy.push(0);
    }
    this.by[node] = (this.by[node] ?? 0) + n;
    this.waitedBy[node] = (this.waitedBy[node] ?? 0) + waited;
    this.first = Math.min(this.first, node);
    this.total += n;
    this.waited += waited;
  }

  /** Takes `k` of the first node, the work waiting today in its share, noting it as answered. */
  #takeFirst(group: number, k: number, answered: Answered): void {
    const n = this.by[this.first] ?? 0;
    const w = n > NONE ? ((this.waitedBy[this.first] ?? 0) * Math.min(1, k / n)) : 0;
    if (k > 0) answered.push([group, this.first, k, w]);
    this.by[this.first] = n - k;
    this.waitedBy[this.first] = (this.waitedBy[this.first] ?? 0) - w;
    this.total -= k;
    this.waited -= w;
  }

  #next(): void {
    this.by[this.first] = 0;
    this.waitedBy[this.first] = 0;
    this.first += 1;
  }

  /**
   * Takes whole prompts from the front while they fit in `room` ms, each at its node's `price`, stopping at the
   * first that doesn't; part prompts are taken whole when they fit. Gives the ms taken, and whether all were.
   */
  takeWithin(group: number, room: number, price: (node: number) => number, answered: Answered): [number, boolean] {
    let used = 0;
    while (this.first < this.by.length) {
      const n = this.by[this.first] ?? 0;
      if (n > NONE) {
        const each = Math.max(1, price(this.first));
        // A part prompt that fits is taken whole.
        const k = n * each <= room - used ? n : Math.min(n, Math.max(0, Math.floor((room - used) / each)));
        this.#takeFirst(group, k, answered);
        used += k * each;
        if (n - k > NONE) return [used, false];
      }
      this.#next();
    }
    this.total = 0;
    this.waited = 0;
    return [used, true];
  }

  take(group: number, n: number, answered: Answered): void {
    let left = n;
    while (left > NONE && this.first < this.by.length) {
      const k = this.by[this.first] ?? 0;
      const t = Math.min(k, left);
      this.#takeFirst(group, t, answered);
      left -= t;
      if (k - t <= NONE) this.#next();
    }
    if (this.first >= this.by.length) {
      this.total = 0;
      this.waited = 0;
    }
  }
}

/** What the day's offer leaves, and how the estimate reads the days ahead. */
export interface Start {
  /** What waits, by `group * 2 + (new ? 1 : 0)`. */
  left: Map<number, number>;
  /** The due prompts read for today, in the day's order, and today's offer. */
  read: readonly Asked[];
  offered: readonly Asked[];
  /** Prompts due by `dueBy`: each one's due time, last answer, answers so far, card, place and deck. */
  due: readonly { due: number; last: number | null; reps: number; card: string; ord: number; deck: string }[];
  /** Prompts not yet due: each one's due time, last answer, answers so far and group. */
  later: readonly { due: number; last: number | null; reps: number; group: number; card: string; ord: number; after?: { day: number; group: number } }[];
  day: ZonedDay;
  dueBy: number;
  /** The time of day `n` (today 0). */
  budget: (n: number) => number;
  /** Everyone's prices, and a deck's. */
  costs: Costs;
  costsOf: (deck: string) => Costs;
  /** The current new prompts today's offer leaves out, by deck. */
  newWaiting: ReadonlyMap<string, number>;
  ownShare: number;
  /** Current new prompts outside the coming decks waiting after today, by mark (must-learn, nice), counted by the day ahead each leaves current on. */
  ageing: [number[], number[]];
  /** New prompts that join on day `n` with `time`, by key (a spread's). */
  arrive: (n: number, time: number, joining: Map<number, number>) => void;
  /** Each near rank's end: the day its deck has no date within the near days, and by key the share of what then stays current (the rest is older). */
  nearEnds: ReadonlyMap<number, NearEnd>;
}

/** When a near deck stops being near by its dates, as the offer reads it on that day. */
export interface NearEnd {
  day: number;
  /** By key (`group * 2 + (new ? 1 : 0)`), the share of the rank's prompts that stay current: all while another date is coming, else those added since the cut. */
  current: ReadonlyMap<number, number>;
}

/**
 * What falls due on each day after today, by group, with the node its answers take, read a stretch at a time as
 * the estimate reaches it, as the core reads it: each stretch twice the days read so far, counted a day each and
 * then a week each (spread evenly over the week), and answered as the few soonest from its middle on are.
 */
function fallingDue(start: Start, returns: Returns): (n: number) => Answered {
  const { day, dueBy } = start;
  const bounds: number[] = [];
  for (let n = 0; n <= MOST_DAYS; n += 1) bounds.push(n === 1 ? dueBy + 1 : startOfDay(day.zone, day.localDay + n));
  const later = [...start.later].sort((a, b) => a.due - b.due || (a.card < b.card ? -1 : a.card > b.card ? 1 : 0) || a.ord - b.ord);
  const sample = (from: number): [Memory, number][] =>
    later
      .filter((p) => p.due >= from)
      .slice(0, SAMPLE)
      .flatMap((p): [Memory, number][] => (p.last === null ? [] : [[{ reps: p.reps, intervalMs: p.due - p.last }, p.due - p.last]]));
  const byDay = new Map<number, Answered>();
  const read = (from: number, to: number) => {
    const middle = Math.floor((from + to) / 2);
    let asked = sample(bounds[middle] ?? Infinity);
    if (asked.length === 0) asked = sample(bounds[from] ?? Infinity);
    const node = returns.like(asked, Math.max(1, middle));
    for (let n = from; n < to; ) {
      const end = Math.min(to, n + (n < WEEKLY_FROM ? 1 : 7));
      const counts = new Map<number, number>();
      for (const p of later) {
        // A near deck's prompts falling due once its dates no longer keep it near take the group the offer then gives them.
        const group = p.after && n >= p.after.day ? p.after.group : p.group;
        if ((bounds[n] ?? 0) <= p.due && p.due < (bounds[end] ?? -Infinity)) counts.set(group, (counts.get(group) ?? 0) + 1);
      }
      for (let d = n; d < end; d += 1) {
        const of = byDay.get(d) ?? [];
        for (const [group, k] of counts) of.push([group, node, k / (end - n), 0]);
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

/**
 * What waits after today's offer, in parts in the day's order, as the core asks about it: the prompt at the middle
 * of each of a few equal stretches of all that is due, most overdue first, those read for today being the most
 * overdue and standing for none but them.
 */
function waitingParts(start: Start, returns: Returns): { parts: number[]; decks: string[] } {
  const due = [...start.due].sort((a, b) => a.due - b.due || (a.card < b.card ? -1 : a.card > b.card ? 1 : 0) || a.ord - b.ord);
  const k = Math.min(MOST_SAMPLED, due.length);
  const sample: [Memory, number][] = [];
  const decks: string[] = [];
  for (let j = 0; j < k; j += 1) {
    const p = due[Math.floor(((2 * j + 1) * due.length) / (2 * k))];
    if (p && p.last !== null) {
      sample.push([{ reps: p.reps, intervalMs: p.due - p.last }, start.dueBy - p.last]);
      decks.push(p.deck);
    }
  }
  const per = Math.max(1, Math.ceil(sample.length / PARTS));
  const parts: number[] = [];
  for (let i = 0; i < sample.length; i += per) parts.push(returns.like(sample.slice(i, i + per), 0));
  return { parts, decks };
}

/**
 * What waits is priced at, as the core prices it, each deck counting as much as it has waiting: due prompts at the
 * mean of the decks of the prompts sampled through it; new prompts at the mean of the decks of the current new
 * prompts today's offer leaves out, weighted by how many each has, as those are the new prompts that hold due work back.
 */
function waitingCosts(start: Start, decks: readonly string[]): Costs {
  const costs = { ...start.costs };
  if (decks.length > 0) {
    const each = decks.map(start.costsOf);
    costs.seen = each.reduce((s, c) => s + c.seen, 0) / decks.length;
    costs.again = each.reduce((s, c) => s + c.again, 0) / decks.length;
  }
  let sum = 0;
  let count = 0;
  for (const [deck, n] of start.newWaiting) {
    sum += n * start.costsOf(deck).new;
    count += n;
  }
  if (count > 0) costs.new = sum / count;
  return costs;
}

/** The day within a step (1 its first) by which its days' `times` reach `part` (0 to 1) of their sum. */
function withinStep(times: readonly number[], part: number): number {
  const target = part * times.reduce((a, b) => a + b, 0);
  let sum = 0;
  for (const [i, t] of times.entries()) {
    sum += t;
    if (t > 0 && sum >= target) return i + 1;
  }
  return Math.max(1, times.length);
}

/** The days until the due work waiting today is done, today counting as the first. */
export function catchingUp(start: Start): number {
  const returns = new Returns();
  // Each group's sample: its first due prompts read, spread through them.
  const groups = new Map<number, Asked[]>();
  for (const a of start.read) {
    if (a.isNew || a.group === AHEAD) continue;
    const found = groups.get(a.group);
    if (found) found.push(a);
    else groups.set(a.group, [a]);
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
      byGroup.set(group, returns.like(sample, 0));
      asked.push(...sample);
    }
  }
  const { parts, decks } = waitingParts(start, returns);
  const costs = waitingCosts(start, decks);
  let all: number | null = null;
  const of = (group: number): number => {
    const found = byGroup.get(group);
    if (found !== undefined) return found;
    all ??= returns.like(asked, 0);
    return all;
  };
  const unseen = returns.unseen();
  const coming: Answered[] = Array.from({ length: MOST_DAYS }, () => []);
  /** Schedules what answers over the `step` days from `day` lead to: what comes back within them comes back on the day after them. */
  const answer = (day: number, answered: Readonly<Answered>, step = 1) => {
    for (const [group, node, n, waited] of answered) {
      for (const b of returns.back(node, day)) coming[day + Math.max(b.after, step)]?.push([group, b.node, n * b.share, waited * b.share]);
    }
  };
  // Today's offer is answered today: its due prompts are work waiting today.
  const today = new Map<number, number>();
  for (const a of start.offered) {
    if (a.group === AHEAD) continue;
    const key = a.group * 2 + (a.isNew ? 1 : 0);
    today.set(key, (today.get(key) ?? 0) + 1);
  }
  answer(
    0,
    [...today.entries()]
      .sort((a, b) => a[0] - b[0])
      .map(([key, n]): [number, number, number, number] => (key % 2 === 1 ? [key >> 1, unseen, n, 0] : [key >> 1, of(key >> 1), n, n])),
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
  // Due prompts wait in equal parts of those asked about through all that is due, in order.
  for (const [key, n] of start.left) {
    if (key % 2 === 1) pool(key).add(unseen, n, 0);
    else if (parts.length === 0) pool(key).add(of(key >> 1), n, n);
    else for (const part of parts) pool(key).add(part, n / parts.length, n / parts.length);
  }
  const inOrder = () => [...left.entries()].sort((a, b) => a[0] - b[0]);
  // Each answer is priced as the offer prices it.
  const takeInOrder = (day: number, isOlder: boolean, room: number, answered: Answered): number => {
    let used = 0;
    for (const [key, p] of inOrder()) {
      if ((((key >> 1) & OLDER) !== 0) !== isOlder || p.total <= NONE) continue;
      const isNew = key % 2 === 1;
      const [taken, all] = p.takeWithin(key >> 1, room - used, (node) => (isNew ? costs.new : dueCost(costs, returns.forgotten(node, day))), answered);
      used += taken;
      if (!all) break;
    }
    return used;
  };
  /** How much of the work waiting today is still to answer: not yet answered, or come back due. */
  const waitedLeft = () => inOrder().reduce((sum, [, p]) => sum + p.waited, 0);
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
        to.add(node, n, p.waitedBy[node] ?? 0);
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
        pool((OLDER | nice) * 2 + 1).add(unseen, k, 0);
      }
    }
  };
  /** A near rank whose dates no longer keep its deck near: its prompts, and what comes back to it, take the groups the offer then gives them. */
  const endNearDates = (to: number) => {
    for (const [rank, end] of start.nearEnds) {
      if (end.day >= to) continue;
      for (const [key, p] of inOrder()) {
        if (((key >> 1) & ~NICE) !== rank) continue;
        left.delete(key);
        const nice = (key >> 1) & NICE;
        const share = Math.min(1, Math.max(0, end.current.get(key) ?? 0));
        p.by.forEach((n, node) => {
          const waited = p.waitedBy[node] ?? 0;
          pool((NOT_NEAR | nice) * 2 + (key % 2)).add(node, n * share, waited * share);
          pool((OLDER | nice) * 2 + (key % 2)).add(node, n * (1 - share), waited * (1 - share));
        });
      }
    }
  };
  let days = 1;
  let still = waitedLeft();
  // The last day is the one whose offer leaves none of the work waiting today out.
  while (still >= HALF && days < MOST_DAYS) {
    // A week at a time from WEEKLY_FROM on, as one day with the week's time.
    const step = days < WEEKLY_FROM ? 1 : Math.min(7, MOST_DAYS - days);
    const dayTimes: number[] = [];
    for (let n = days; n < days + step; n += 1) {
      const dayMs = start.budget(n);
      dayTimes.push(dayMs);
      const joining = new Map<number, number>();
      start.arrive(n, dayMs, joining);
      for (const [key, k] of joining) pool(key).add(unseen, k, 0);
      for (const [group, node, k, waited] of coming[n] ?? []) pool(group * 2).add(node, k, waited);
      for (const [group, node, k, waited] of falling(n)) pool(group * 2).add(node, k, waited);
      age(n);
    }
    const time = dayTimes.reduce((a, b) => a + b, 0);
    const withTime = dayTimes.filter((t) => t > 0).length;
    endNearDates(days + step);
    endLearnedNear();
    const isNear = inOrder().some(([key, p]) => key >> 1 < NOT_NEAR && key % 2 === 1 && p.total > NONE);
    const share = isNear ? 75 : Math.min(100, start.ownShare);
    const currentMs = Math.floor((time * share) / 100);
    const answered: Answered = [];
    const before = currentNew();
    let used = takeInOrder(days, false, currentMs, answered);
    used += takeInOrder(days, true, time - used, answered);
    used += takeInOrder(days, false, time - used, answered);
    if (used <= 0 && time > 0) {
      // A day too short for any prompt still offers one, on each day with time: current sorts first.
      const first = inOrder().find(([, p]) => p.total > NONE);
      if (first) first[1].take(first[0] >> 1, Math.min(withTime, first[1].total), answered);
    }
    // What the day took of current's new prompts comes off those that age, in their share of what waited.
    const after = currentNew();
    for (const mark of [0, 1]) {
      const taken = (before[mark] ?? 0) - (after[mark] ?? 0);
      const waited = before[mark] ?? 0;
      if (taken > NONE && waited > NONE) takeAgeing(mark, taken * Math.min(1, (ageing[mark] ?? []).reduce((a, b) => a + b, 0) / waited));
    }
    answer(days, answered, step);
    const was = still;
    still = waitedLeft();
    if (still < HALF && step > 1) {
      // Done within the week: on the day the week's time reaches its share of the week's taking of what waited.
      const part = Math.min(1, Math.max(0, (was - HALF) / Math.max(was - still, NONE)));
      return days + withinStep(dayTimes, part);
    }
    days += step;
  }
  return days;
}
