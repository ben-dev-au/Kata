// SPDX-License-Identifier: AGPL-3.0-or-later
// The made-up core's Stats, worked out as `crates/kata-core/src/store/stats.rs`
// works them out, from what the fake keeps.

import type { Grade, NextDay, Stats } from "./api";
import { dayIn, startOfDay, type ZonedDay } from "./zoned";

/** How many days `studied` covers, today last. */
export const STUDIED_DAYS = 30;

/** One answer the fake recorded. */
export interface StatsAnswer {
  card: string;
  key: string;
  at: number;
  grade: Grade;
  /** Not undone. */
  live: boolean;
}

/** A prompt a card asks now, its answers (live, in time order) with whether each left it strong. */
export interface StatsPrompt {
  card: string;
  answers: readonly { at: number; strong: boolean }[];
  /** Strong now with no answer here: the made-up library drew it so, from `since`. */
  drawnStrong: { since: number } | null;
}

export interface StatsSource {
  answers: readonly StatsAnswer[];
  /** Every prompt every live card asks. */
  prompts: readonly StatsPrompt[];
  /** When each prompt that can be studied is due; never-answered ones are left out. */
  due: readonly number[];
  /** The usual time a seen prompt takes (ms). */
  seenMs: number;
  dailyMinutes: number | null;
}

/** What the Stats screen shows on `day`. */
export function statsOf(source: StatsSource, day: ZonedDay): Stats {
  const { studied, rightFirstTime } = studiedOf(source.answers, day);
  return { mastered: masteredOf(source.prompts, day.zone), studied, rightFirstTime, nextWeek: nextWeekOf(source, day) };
}

/** Each of the last 30 days' bounds, oldest first, then today's end. */
function bounds(day: ZonedDay): number[] {
  const out: number[] = [];
  for (let back = STUDIED_DAYS - 1; back >= 0; back -= 1) out.push(startOfDay(day.zone, day.localDay - back));
  out.push(day.end);
  return out;
}

function studiedOf(answers: readonly StatsAnswer[], day: ZonedDay): { studied: number[]; rightFirstTime: number | null } {
  const edges = bounds(day);
  // Each (day, card)'s first answer: the earliest, ties by the order given.
  const first = new Map<string, { index: number; at: number; grade: Grade }>();
  for (const a of answers) {
    if (!a.live || a.at < (edges[0] ?? 0) || a.at >= day.end) continue;
    let index = 0;
    while (index + 1 < STUDIED_DAYS && (edges[index + 1] ?? Infinity) <= a.at) index += 1;
    const key = `${String(index)}/${a.card}`;
    const kept = first.get(key);
    if (kept === undefined || a.at < kept.at) first.set(key, { index, at: a.at, grade: a.grade });
  }
  const studied = Array.from({ length: STUDIED_DAYS }, () => 0);
  let right = 0;
  for (const { index, grade } of first.values()) {
    studied[index] = (studied[index] ?? 0) + 1;
    if (grade === "good" || grade === "easy") right += 1;
  }
  return { studied, rightFirstTime: first.size === 0 ? null : right / first.size };
}

type Span = readonly [number, number];

/** A prompt's strong spans: from the answer that made it strong to the one that made it weak, the last open. */
function spansOf(prompt: StatsPrompt): Span[] {
  const spans: Span[] = [];
  let open: number | null = prompt.drawnStrong?.since ?? null;
  for (const { at, strong } of prompt.answers) {
    if (open === null && strong) open = at;
    else if (open !== null && !strong) {
      spans.push([open, at]);
      open = null;
    }
  }
  if (open !== null) spans.push([open, Infinity]);
  return spans;
}

/** The spans both lists cover. */
function overlap(a: readonly Span[], b: readonly Span[]): Span[] {
  const out: Span[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    const [af, at] = a[i] ?? [0, 0];
    const [bf, bt] = b[j] ?? [0, 0];
    const from = Math.max(af, bf);
    const to = Math.min(at, bt);
    if (from < to) out.push([from, to]);
    if (at < bt) i += 1;
    else j += 1;
  }
  return out;
}

/**
 * Cards mastered over time: a card while every prompt it asks is strong.
 * Deleted cards are gone from the fake whole, so unlike the core's their
 * past mastery goes with them.
 */
function masteredOf(prompts: readonly StatsPrompt[], zone: string): [number, number][] {
  const byCard = new Map<string, Span[][]>();
  for (const prompt of prompts) byCard.set(prompt.card, [...(byCard.get(prompt.card) ?? []), spansOf(prompt)]);
  const changes: [number, number][] = [];
  for (const lists of byCard.values()) {
    const [head, ...rest] = lists;
    if (head === undefined) continue;
    for (const [from, to] of rest.reduce(overlap, head)) {
      changes.push([from, 1]);
      if (to !== Infinity) changes.push([to, -1]);
    }
  }
  changes.sort((x, y) => x[0] - y[0] || x[1] - y[1]);
  const out: [number, number][] = [];
  let count = 0;
  let i = 0;
  while (i < changes.length) {
    const local = dayIn(zone, changes[i]?.[0] ?? 0).localDay;
    const end = startOfDay(zone, local + 1);
    while (i < changes.length && (changes[i]?.[0] ?? 0) < end) {
      count += changes[i]?.[1] ?? 0;
      i += 1;
    }
    if (out.at(-1)?.[1] !== count) out.push([local, Math.max(0, count)]);
  }
  return out;
}

function nextWeekOf(source: StatsSource, day: ZonedDay): NextDay[] {
  return Array.from({ length: 7 }, (_, n) => {
    const from = n === 0 ? -Infinity : startOfDay(day.zone, day.localDay + n);
    const to = startOfDay(day.zone, day.localDay + n + 1);
    const prompts = source.due.filter((due) => due >= from && due < to).length;
    return { localDay: day.localDay + n, prompts, minutes: Math.ceil((prompts * source.seenMs) / 60_000), dailyMinutes: source.dailyMinutes };
  });
}
