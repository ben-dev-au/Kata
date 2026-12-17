<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The next 7 days' load in minutes against the daily time, a dashed line.
     A day over says so in words, in no colour of alarm. -->
<script lang="ts">
  import type { NextDay } from "../core/api";
  import { dayWords } from "../nav/days";
  import { bars } from "./svg";

  interface Props {
    nextWeek: readonly NextDay[];
    today: number;
  }

  const { nextWeek, today }: Props = $props();
  const WIDTH = 320;
  const HEIGHT = 80;
  const daily = $derived(nextWeek[0]?.dailyMinutes ?? null);
  /** Each bar takes its day's seventh, inset, so it stands over its day's words. */
  const INSET = 6;
  const drawn = $derived(bars(nextWeek.map((d) => d.minutes), { width: WIDTH, height: HEIGHT, gap: 0, top: daily ?? 0 }));
  const top = $derived(Math.max(daily ?? 0, ...nextWeek.map((d) => d.minutes)));
  const dailyY = $derived(daily !== null && top > 0 ? HEIGHT - (daily / top) * HEIGHT : null);
  const over = (d: NextDay) => d.dailyMinutes !== null && d.minutes > d.dailyMinutes;
  const n = (count: number) => count.toLocaleString("en-AU");
</script>

<p class="note">{daily === null ? "No daily time is set, so everything due is ready each day." : `Your daily time is ${n(daily)} min.`}</p>
<svg data-chart aria-hidden="true" viewBox="0 0 {WIDTH} {HEIGHT + 1}" preserveAspectRatio="none">
  <line class="base" x1="0" x2={WIDTH} y1={HEIGHT + 0.5} y2={HEIGHT + 0.5} />
  {#each drawn as bar, i (i)}
    {#if bar.height > 0}
      <rect class:today={i === 0} x={bar.x + INSET} y={bar.y} width={bar.width - 2 * INSET} height={bar.height} rx="2" />
    {/if}
  {/each}
  {#if dailyY !== null}
    <line class="daily" x1="0" x2={WIDTH} y1={dailyY} y2={dailyY} />
  {/if}
</svg>
<ol class="days" aria-hidden="true">
  {#each nextWeek as day (day.localDay)}
    <li data-day data-over={over(day) ? "" : undefined}>
      <span class="name">{dayWords(day.localDay, today)}</span>
      <span class="minutes">{n(day.minutes)} min{over(day) ? ", over" : ""}</span>
    </li>
  {/each}
</ol>
<table class="visually-hidden">
  <caption>Due over the next 7 days</caption>
  <thead><tr><th scope="col">Day</th><th scope="col">Due</th><th scope="col">Minutes</th></tr></thead>
  <tbody>
    {#each nextWeek as day (day.localDay)}
      <tr>
        <th scope="row">{dayWords(day.localDay, today)}</th>
        <td>{n(day.prompts)}</td>
        <td>{n(day.minutes)}{over(day) ? ", over your daily time" : ""}</td>
      </tr>
    {/each}
  </tbody>
</table>

<style>
  .note {
    margin: 0;
    color: var(--muted);
    font-size: 0.875rem;
  }

  svg {
    display: block;
    width: 100%;
    height: 5rem;
    margin-top: 0.75rem;
  }

  rect {
    fill: color-mix(in srgb, var(--muted) 55%, transparent);
  }

  rect.today {
    fill: var(--ink);
  }

  .base {
    stroke: var(--line);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }

  .daily {
    stroke: var(--ink);
    stroke-width: 1;
    stroke-dasharray: 4 3;
    vector-effect: non-scaling-stroke;
  }

  .days {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    margin: 0.375rem 0 0;
    padding: 0;
    list-style: none;
    text-align: center;
  }

  .name {
    display: block;
    font-size: 0.75rem;
    font-weight: 600;
  }

  .minutes {
    display: block;
    color: var(--muted);
    font-size: 0.6875rem;
    font-variant-numeric: tabular-nums;
  }

  [data-over] .minutes {
    color: var(--ink);
    font-weight: 600;
  }
</style>
