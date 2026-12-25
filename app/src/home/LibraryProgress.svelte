<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How far every card has got, as one bar with its counts: the key to the
     small bar on each deck (decision 169), as the day's ring is to theirs. -->
<script lang="ts">
  import type { DeckSummary } from "../core/api";
  import ProgressBar from "./ProgressBar.svelte";

  const { decks }: { decks: readonly DeckSummary[] } = $props();
  const n = (count: number) => count.toLocaleString("en-AU");
  const sum = (key: "total" | "mastered" | "learning" | "unreviewed") => decks.reduce((all, deck) => all + deck[key], 0);
  const total = $derived(sum("total"));
  const mastered = $derived(sum("mastered"));
  const learning = $derived(sum("learning"));
  const fresh = $derived(sum("unreviewed"));
  /** Only when there are any: the parts then add up to the total. */
  const suspended = $derived(total - mastered - learning - fresh);
  const parts = $derived([
    { part: "mastered", count: mastered },
    { part: "learning", count: learning },
    { part: "new", count: fresh },
    ...(suspended > 0 ? [{ part: "suspended", count: suspended }] : []),
  ]);
</script>

{#if total > 0}
  <div class="library" data-library-progress>
    <div class="words">
      <p data-total><b>{n(total)}</b> {total === 1 ? "card" : "cards"} in all</p>
      <ul>
        {#each parts as { part, count } (part)}
          <li data-part={part}><i class={part} aria-hidden="true"></i><span><b>{n(count)}</b> {part}</span></li>
        {/each}
      </ul>
    </div>
    <ProgressBar {mastered} {learning} {fresh} {total} />
  </div>
{/if}

<style>
  /* At the largest text sizes a word may break, but never runs out of the panel. */
  .library {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    overflow-wrap: anywhere;
    gap: 0.75rem;
    padding: var(--space-pad);
    border-top: 1px solid var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
    font-variant-numeric: tabular-nums;
    --bar-max: none;
    --bar-height: 0.5rem;
  }

  .words {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 0.25rem 1.25rem;
  }

  p,
  ul {
    margin: 0;
    padding: 0;
  }

  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    list-style: none;
  }

  li {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-width: 0;
  }

  b {
    color: var(--ink);
    font-weight: 600;
  }

  i {
    flex: none;
    width: 0.875rem;
    height: 0.3125rem;
    border-radius: 999px;
  }

  .mastered {
    background: var(--done);
  }

  .learning {
    background: var(--learn);
  }

  .new {
    background: var(--fresh);
  }

  .suspended {
    box-shadow: inset 0 0 0 1px var(--line);
  }

  @container (min-width: 32rem) {
    .library {
      font-size: 0.9375rem;
    }

    ul {
      column-gap: 1.25rem;
    }
  }
</style>
