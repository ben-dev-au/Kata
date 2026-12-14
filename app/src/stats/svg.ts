// SPDX-License-Identifier: AGPL-3.0-or-later
// The Stats charts' shapes as plain SVG numbers and paths: no chart library.

const DAY_MS = 86_400_000;

export interface Bar {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * `values` as bars standing on the bottom of a `width` by `height` box,
 * `gap` apart, scaled so the tallest (or `top`, if higher) fills it.
 */
export function bars(values: readonly number[], box: { width: number; height: number; gap: number; top?: number }): Bar[] {
  const top = Math.max(box.top ?? 0, ...values);
  const width = (box.width - box.gap * (values.length - 1)) / values.length;
  return values.map((value, i) => {
    const height = top > 0 ? (value / top) * box.height : 0;
    return { x: i * (width + box.gap), y: box.height - height, width, height };
  });
}

const n = (value: number) => String(Number(value.toFixed(2)));

/**
 * Counts by day (`[day, count]`, oldest first) as a step line from the first
 * day to the end of `today`, each count held until the next, scaled so the
 * highest fills `height`; and the same closed down to the bottom, to fill.
 */
export function steps(points: readonly (readonly [number, number])[], box: { today: number; width: number; height: number }): { line: string; area: string } {
  const first = points[0]?.[0] ?? box.today;
  const span = box.today + 1 - first;
  const top = Math.max(0, ...points.map(([, count]) => count));
  const x = (day: number) => ((day - first) / span) * box.width;
  const y = (count: number) => (top > 0 ? box.height - (count / top) * box.height : box.height);
  let line = "";
  for (const [i, [day, count]] of points.entries()) {
    line += i === 0 ? `M${n(x(day))} ${n(y(count))}` : `H${n(x(day))}V${n(y(count))}`;
  }
  line += `H${n(box.width)}`;
  return { line, area: `${line}V${n(box.height)}H${n(x(first))}Z` };
}

/** `day` (days since 1970) said from `today`: "Today", "Yesterday", "Tomorrow", a weekday within the week, else the date ("3 Dec"). */
export function dayWords(day: number, today: number): string {
  const away = day - today;
  if (away === 0) return "Today";
  if (away === -1) return "Yesterday";
  if (away === 1) return "Tomorrow";
  const date = new Date(day * DAY_MS);
  if (Math.abs(away) < 7) return date.toLocaleDateString("en-AU", { weekday: "short", timeZone: "UTC" });
  return date.toLocaleDateString("en-AU", { day: "numeric", month: "short", timeZone: "UTC" });
}
