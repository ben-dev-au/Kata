<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck on Home: its stack, name, how far along it is, and what's due. -->
<script lang="ts">
  import type { DeckSummary } from "../core/api";
  import Stack from "./Stack.svelte";
  import { stackOf } from "./stack";

  interface Props {
    deck: DeckSummary;
    /** Open the deck; `from` is the item pressed. */
    onopen: (from: HTMLElement) => void;
  }

  const { deck, onopen }: Props = $props();
  const n = (count: number) => count.toLocaleString("en-AU");
  const stack = $derived(stackOf(deck.id, { due: deck.dueCards, mastered: deck.mastered, total: deck.total }));
  const sub = $derived(
    deck.total === 0
      ? "No cards yet"
      : `${n(deck.mastered)} of ${n(deck.total)} mastered${deck.dueCards > 0 ? "" : ". Resting."}`,
  );
</script>

<!-- The sheets sit beside the button, under it: the button is the top sheet alone. -->
<div class="item" style:margin-bottom="{(stack.pad + 10).toFixed(0)}px">
  <Stack {stack} />
  <button
    class="row"
    data-deck={deck.id}
    data-due={deck.dueCards}
    data-mastered={deck.mastered}
    style:transform={stack.tilt === 0 ? undefined : `rotate(${stack.tilt.toFixed(2)}deg)`}
    onclick={(e) => onopen(e.currentTarget)}
  >
    <span class="name" data-name dir="auto">{deck.name}</span>
    <span class="sub">{sub}</span>
    {#if deck.dueCards > 0}
      <span class="end"><b>{n(deck.dueCards)}</b><small>due</small></span>
    {:else if deck.reviewedToday > 0}
      <span class="end">
        <svg class="tick" data-tick viewBox="0 0 24 20" aria-hidden="true">
          <path d="M2.4 11 Q5.8 13.2 9.1 18.4 Q13.9 7.2 22.6 1.2" class="stroke" />
          <path d="M2.4 11 Q5.8 13.2 9.1 18.4 Q13.9 7.2 22.6 1.2" transform="translate(.5 .4)" class="echo" />
        </svg>
        <small>done today</small>
      </span>
    {:else if deck.total > 0}
      <span class="end">
        <svg class="mark" data-mastered-mark viewBox="0 0 12 12" aria-hidden="true">
          <circle cx="6" cy="6" r="5.4" />
          <path d="M3.5 6.1l1.7 1.7 3.3-3.5" />
        </svg>
      </span>
    {/if}
  </button>
</div>

<style>
  /* In the stylesheet, not style attributes: the content policy refuses those. */
  .stroke {
    stroke-width: 2.2;
    opacity: 0.85;
  }

  .echo {
    stroke-width: 1.1;
    opacity: 0.3;
  }

  .item {
    position: relative;
  }

  .row {
    position: relative;
    display: grid;
    width: 100%;
    border: 0;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: pointer;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 0.75rem;
    align-items: center;
    min-height: 3.625rem;
    padding: 0.625rem 0.875rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .name {
    font-weight: 600;
    font-size: 0.96875rem;
    line-height: 1.3;
    overflow-wrap: anywhere;
    /* A name synced from elsewhere can be very long: show the start of it. */
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    overflow: hidden;
  }

  .sub {
    grid-column: 1;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .end {
    grid-column: 2;
    grid-row: 1 / span 2;
    display: grid;
    justify-items: end;
    line-height: 1.1;
    text-align: end;
    white-space: nowrap;
  }

  .end b {
    font-size: 1.3125rem;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  .end small {
    color: var(--muted);
    font-size: 0.78125rem;
  }

  .tick {
    width: 1.5rem;
    height: 1.25rem;
  }

  .tick path {
    fill: none;
    stroke: var(--pen);
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .mark {
    width: 1.25rem;
    height: 1.25rem;
  }

  .mark circle {
    fill: var(--done);
  }

  .mark path {
    fill: none;
    stroke: var(--surface);
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
