<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Stats (decision 69): mastered over time, cards studied each day, right
     first time and the next week's load. Progress without pressure: no
     streaks, no rankings, and a gap is just a gap. Read on each visit and
     each change; a later read always wins. -->
<script lang="ts">
  import type { Stats } from "../core/api";
  import { useApp } from "../nav/context";
  import Mastered from "../stats/Mastered.svelte";
  import NextWeek from "../stats/NextWeek.svelte";
  import Studied from "../stats/Studied.svelte";
  import PageHead from "./PageHead.svelte";

  const { library } = useApp();
  let stats = $state.raw<Stats | null>(null);
  let failed = $state(false);
  /** Bumped by Try again, to read once more. */
  let tries = $state(0);
  let reads = 0;

  $effect(() => {
    void library.changes;
    void tries;
    const read = ++reads;
    library.core.stats(library.day).then(
      (found) => {
        if (read === reads) {
          stats = found;
          failed = false;
        }
      },
      () => {
        if (read === reads) failed = true;
      },
    );
  });

  const today = $derived(stats?.nextWeek[0]?.localDay ?? 0);
  /** Nothing to show: no mastery ever, nothing in the last 30 days, and nothing due this week. */
  const empty = $derived(
    stats !== null &&
      stats.mastered.length === 0 &&
      stats.studied.every((cards) => cards === 0) &&
      stats.nextWeek.every((day) => day.prompts === 0),
  );
</script>

<PageHead title="Stats" sub="Progress counts. Gaps don't." />

{#if failed}
  <p class="quiet" role="alert">
    {stats === null ? "Kata couldn't count your progress." : "Kata couldn't update your progress. These are the last counts."}
  </p>
  <button class="btn" onclick={() => (tries += 1)}>Try again</button>
{/if}
{#if stats === null}
  {#if !failed}<p class="quiet">Counting your progress.</p>{/if}
{:else if empty}
  <p class="quiet">Study a deck and your progress shows here.</p>
{:else}
  <div class="parts">
    <section class="part" aria-labelledby="stats-mastered">
      <h2 id="stats-mastered" class="section">Mastered</h2>
      <Mastered mastered={stats.mastered} {today} />
    </section>
    <section class="part" aria-labelledby="stats-studied">
      <h2 id="stats-studied" class="section">Studied</h2>
      <Studied studied={stats.studied} {today} />
    </section>
    <section class="part" aria-labelledby="stats-right">
      <h2 id="stats-right" class="section">Right first time</h2>
      {#if stats.rightFirstTime === null}
        <p class="note">Shows once you study a card.</p>
      {:else}
        <p class="share"><span data-share>{Math.round(stats.rightFirstTime * 100)}%</span></p>
        <p class="note">of each day's first answers were Good or Easy, over the last 30 days</p>
      {/if}
    </section>
    <section class="part" aria-labelledby="stats-week">
      <h2 id="stats-week" class="section">Next 7 days</h2>
      <NextWeek nextWeek={stats.nextWeek} {today} />
    </section>
  </div>
{/if}

<style>
  .quiet {
    margin: 1.5rem 0 0.75rem;
    color: var(--muted);
  }

  .parts {
    display: grid;
    gap: 0.875rem;
    margin-top: 1rem;
  }

  :global(.wide) .parts {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: start;
  }

  .part {
    padding: 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .section {
    margin: 0;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .share {
    margin: 0.5rem 0 0;
    font-size: 2.5rem;
    font-weight: 700;
    line-height: 1;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
  }

  .note {
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
