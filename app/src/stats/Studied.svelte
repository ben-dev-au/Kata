<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Cards studied on each of the last 30 days. A day without study is the
     plain baseline: gaps are allowed, never marked. -->
<script lang="ts">
  import { dayWords } from "../nav/days";
  import { bars } from "./svg";

  interface Props {
    /** Cards answered on each of the last 30 days, today last. */
    studied: readonly number[];
    today: number;
  }

  const { studied, today }: Props = $props();
  const WIDTH = 320;
  const HEIGHT = 80;
  const total = $derived(studied.reduce((sum, cards) => sum + cards, 0));
  const drawn = $derived(bars(studied, { width: WIDTH, height: HEIGHT, gap: 3 }));
  const dayOf = (i: number) => today - (studied.length - 1 - i);
  const n = (count: number) => count.toLocaleString("en-AU");
</script>

<p class="note">{n(total)} {total === 1 ? "card" : "cards"} in the last 30 days</p>
<svg data-chart aria-hidden="true" viewBox="0 0 {WIDTH} {HEIGHT + 1}" preserveAspectRatio="none">
  <line class="base" x1="0" x2={WIDTH} y1={HEIGHT + 0.5} y2={HEIGHT + 0.5} />
  {#each drawn as bar, i (i)}
    {#if bar.height > 0}
      <rect class:today={i === drawn.length - 1} x={bar.x} y={bar.y} width={bar.width} height={bar.height} rx="1.5" />
    {/if}
  {/each}
</svg>
<p class="ends" aria-hidden="true"><span>{dayWords(dayOf(0), today)}</span><span>Today</span></p>
<table class="visually-hidden">
  <caption>Cards studied each day</caption>
  <thead><tr><th scope="col">Day</th><th scope="col">Cards</th></tr></thead>
  <tbody>
    {#each studied as cards, i (i)}
      <tr><th scope="row">{dayWords(dayOf(i), today)}</th><td>{n(cards)}</td></tr>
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

  .ends {
    display: flex;
    justify-content: space-between;
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.75rem;
  }
</style>
