<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Cards mastered so far, and how that grew: a step line in mastered's
     colour, with a table of its recent changes to read. -->
<script lang="ts">
  import { dayWords } from "../nav/days";
  import { steps } from "./svg";

  interface Props {
    /** Each day the count changed on, with its count at that day's end, oldest first. */
    mastered: readonly (readonly [number, number])[];
    today: number;
  }

  const { mastered, today }: Props = $props();
  const WIDTH = 320;
  const HEIGHT = 96;
  const now = $derived(mastered.at(-1)?.[1] ?? 0);
  const drawn = $derived(steps(mastered, { today, width: WIDTH, height: HEIGHT }));
  /** The table reads the last dozen changes: enough to hear the trend, not a year of rows. */
  const recent = $derived(mastered.slice(-12));
  const n = (count: number) => count.toLocaleString("en-AU");
</script>

<p class="now"><span data-now>{n(now)}</span></p>
<p class="note">{now === 1 ? "card mastered so far" : "cards mastered so far"}</p>
{#if mastered.length > 0}
  <svg data-chart aria-hidden="true" viewBox="0 0 {WIDTH} {HEIGHT}" preserveAspectRatio="none">
    <path class="area" d={drawn.area} />
    <path class="line" d={drawn.line} vector-effect="non-scaling-stroke" />
  </svg>
  <p class="ends" aria-hidden="true"><span>{dayWords(mastered[0]?.[0] ?? today, today)}</span><span>Today</span></p>
  <table class="visually-hidden">
    <caption>Cards mastered, by day</caption>
    <thead><tr><th scope="col">Day</th><th scope="col">Mastered</th></tr></thead>
    <tbody>
      {#each recent as [day, count] (day)}
        <tr><th scope="row">{dayWords(day, today)}</th><td>{n(count)}</td></tr>
      {/each}
    </tbody>
  </table>
{/if}

<style>
  .now {
    margin: 0.5rem 0 0;
    font-size: 3.5rem;
    font-weight: 700;
    line-height: 1;
    letter-spacing: -0.03em;
    font-variant-numeric: tabular-nums;
  }

  .note {
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
  }

  svg {
    display: block;
    width: 100%;
    height: 6rem;
    margin-top: 1rem;
  }

  .area {
    fill: color-mix(in srgb, var(--done) 14%, transparent);
  }

  .line {
    fill: none;
    stroke: var(--done);
    stroke-width: 2;
    stroke-linejoin: round;
  }

  .ends {
    display: flex;
    justify-content: space-between;
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.75rem;
  }
</style>
