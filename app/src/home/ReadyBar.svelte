<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What's ready now: everything due, or that nothing is, or how to start. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import type { DeckSummary } from "../core/api";
  import { useApp } from "../nav/context";
  import { readyAll } from "./ready";

  interface Props {
    decks: readonly DeckSummary[];
    /** Shown beside the words when there are no decks: the New control. */
    children?: Snippet;
  }

  // About three reviews a minute.
  const PER_MINUTE = 3;

  const { decks, children }: Props = $props();
  const { review } = useApp();
  const n = (count: number) => count.toLocaleString("en-AU");
  // Cards due (as Browse's due filter counts them) and the new cards
  // Review due takes today; the time is for every prompt they ask, since a
  // reversed card is asked both ways.
  const ready = $derived(readyAll(decks));
  const due = $derived(ready.cards);
  const prompts = $derived(ready.prompts);
  const from = $derived(ready.from);
  const mastered = $derived(decks.reduce((sum, d) => sum + d.mastered, 0));
  const minutes = $derived(Math.max(1, Math.round(prompts / PER_MINUTE)));
</script>

<div class="bar" data-ready>
  {#if decks.length === 0}
    <p class="big">No decks yet. Add one to start.</p>
    {@render children?.()}
  {:else if due > 0}
    <div>
      <span class="label">Ready to review</span>
      <span class="big mono">{n(due)} {due === 1 ? "card" : "cards"}</span>
      <span class="more">About {minutes} min, from {from} {from === 1 ? "deck" : "decks"}</span>
    </div>
    <button class="go" data-review-open onclick={(e) => review.open(e.currentTarget)}>Review all</button>
  {:else}
    <div>
      <span class="big">Nothing due</span>
      <span class="more">Your decks are resting. {n(mastered)} mastered so far.</span>
    </div>
  {/if}
</div>

<style>
  .bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    margin-top: 1.125rem;
    padding: 0.875rem 0.875rem 0.875rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .big {
    display: block;
    margin: 0;
    font-size: 1.25rem;
    font-weight: 700;
    line-height: 1.2;
  }

  .mono {
    font-family: var(--font-mono);
    font-weight: 600;
    font-size: 1.1875rem;
    font-variant-numeric: tabular-nums;
  }

  .label {
    display: block;
    width: fit-content;
    margin-bottom: 0.3125rem;
    padding-bottom: 0.3125rem;
    color: var(--muted);
    font-size: 0.8125rem;
    box-shadow: inset 0 -1.5px 0 var(--danger);
  }

  .more {
    display: block;
    color: var(--muted);
    font-size: 0.84375rem;
  }

  .go {
    min-height: 2.75rem;
    padding: 0 1.25rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font: inherit;
    font-weight: 600;
    font-size: 0.9375rem;
    white-space: nowrap;
    cursor: pointer;
  }

  :global(.wide) .bar {
    padding: 1rem 1rem 1rem 1.25rem;
  }

  :global(.wide) .big {
    font-size: 1.375rem;
  }
</style>
