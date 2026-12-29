<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck on Home (decisions 124 to 133): its pile, its name, how far along
     it is as a bar with the learn-by date at the bar's end, its new cards and
     about how long today's part takes or when it comes round again, and the
     day's ring. -->
<script lang="ts">
  import type { DeckSummary } from "../core/api";
  import Icon from "../nav/Icon.svelte";
  import DayRing from "./DayRing.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import { cardWords, comesRound, mainNumber, newWords, type MainNumber } from "./card";
  import Stack from "./Stack.svelte";
  import { roomFor, stackOf, turned } from "./stack";
  import type { Totals } from "./totals";

  interface Props {
    deck: DeckSummary;
    /** The deck with everything inside it. */
    totals: Totals;
    /** The decks inside it, shown by the name; 0 for none. */
    inside?: number;
    /** Cards or minutes in the ring (decision 128). */
    main: MainNumber;
    /** Now, for the next review's day. */
    now: number;
    /** Open the deck; `from` is the item pressed. */
    onopen: (from: HTMLElement) => void;
    /** Whether the decks inside show under it; `undefined` where it can't expand. */
    expanded?: boolean | undefined;
    ontoggle?: (() => void) | undefined;
  }

  const { deck, totals, inside = 0, main, now, onopen, expanded, ontoggle }: Props = $props();
  const n = (count: number) => count.toLocaleString("en-AU");
  const stack = $derived(stackOf(deck.id, { due: totals.dueCards, mastered: totals.mastered, total: totals.total }));
  const left = $derived(totals.dueCards + totals.fresh);
  const minutes = $derived(mainNumber(totals, "minutes"));
  const shown = $derived(mainNumber(totals, main));
  const finished = $derived(left === 0 && totals.reviewedToday > 0);
  const again = $derived(totals.nextDue === null ? null : comesRound(totals.nextDue, now));
  const label = $derived(cardWords(deck.name, totals, inside, again));
  const learnBy = $derived(totals.learnBy === null ? null : new Date(`${totals.learnBy}T00:00`));
</script>

<!-- The sheets sit beside the card, under it: the card is the top sheet alone.
     Every card keeps the expand column, so names line up (decision 127). -->
<div class="item" style:margin={roomFor(stack)}>
  <Stack {stack} />
  <div class="card" style:transform={stack.tilt === 0 || expanded ? undefined : turned(stack.tilt)}>
    {#if inside > 0 && ontoggle}
      <button class="expand" data-expand={deck.id} aria-expanded={expanded ?? false} aria-label="{deck.name}: {inside === 1 ? "1 deck" : `${n(inside)} decks`} inside" onclick={ontoggle}><Icon name="chevron" /></button>
    {:else}
      <span></span>
    {/if}
    <button
      class="row"
      data-deck={deck.id}
      data-due={totals.dueCards}
      data-mastered={totals.mastered}
      aria-label={label}
      title={deck.name}
      onclick={(e) => onopen(e.currentTarget)}
    >
      <span class="main">
        <span class="nameline">
          <span class="name" data-name dir="auto">{deck.name}</span>
          {#if inside > 0}<span class="inside" data-inside aria-hidden="true"><Icon name="stack" />{n(inside)}</span>{/if}
        </span>
        {#if totals.total > 0}
          <span class="barrow" aria-hidden="true">
            <ProgressBar mastered={totals.mastered} learning={totals.learning} fresh={totals.unreviewed} total={totals.total} />
            {#if learnBy !== null}
              <span class="post" data-learn-by>
                <svg viewBox="0 0 10 15"><path d="M2 14V1.5" /><path d="M2 2h6l-1.4 2.2L8 6.4H2" /></svg>
                {learnBy.toLocaleDateString("en-AU", { day: "numeric", month: "short" })}
              </span>
            {/if}
          </span>
          <span class="meta" aria-hidden="true">
            {#if totals.fresh > 0}
              <!-- Beside the count, not in it (decision 161); it leads where nothing is due. -->
              <span class="new" class:lead={totals.dueCards === 0} data-new><i></i>{newWords(totals)}</span>
            {/if}
            {#if left > 0 && main === "minutes"}
              {#if totals.dueCards > 0}<span data-cards>{n(totals.dueCards)} due</span>{/if}
            {:else if left > 0}
              <span data-time><Icon name="clock" />{n(minutes)} min</span>
            {:else if again !== null}
              <span data-next><Icon name="again" />{again}</span>
            {/if}
          </span>
        {:else}
          <span class="sub">No cards yet</span>
        {/if}
      </span>
      <DayRing done={totals.reviewedToday} fresh={totals.fresh} due={totals.dueCards} left={shown} under={finished ? "done" : main === "minutes" ? "min" : "due"} />
    </button>
  </div>
</div>

<style>
  .item {
    container-type: inline-size;
    position: relative;
  }

  .card {
    position: relative;
    display: grid;
    grid-template-columns: 2.75rem minmax(0, 1fr);
    align-items: stretch;
    min-height: 3.625rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .expand {
    display: grid;
    place-content: center;
    padding: 0;
    border: 0;
    border-radius: var(--radius) 0 0 var(--radius);
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  .expand:hover {
    color: var(--ink);
  }

  .expand:focus-visible {
    outline-offset: -3px;
  }

  .expand :global(.icon) {
    width: 0.875rem;
    height: 0.875rem;
    stroke-width: 2.2;
  }

  .expand[aria-expanded="true"] :global(.icon) {
    transform: rotate(90deg);
  }

  .row {
    position: relative;
    display: grid;
    min-width: 0;
    border: 0;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: pointer;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 0.75rem;
    align-items: center;
    padding: 0.625rem 0.875rem 0.625rem 0;
    border-radius: 0 var(--radius) var(--radius) 0;
    background: none;
  }

  .row:hover .name {
    text-decoration: underline;
    text-underline-offset: 3px;
    text-decoration-thickness: 1px;
  }

  /* Never wider than its room, whatever the text size: words wrap before they reach the ring. */
  .main {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.3125rem;
    min-width: 0;
  }

  .nameline {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
    font-weight: 600;
    font-size: 0.96875rem;
    line-height: 1.3;
  }

  .inside {
    display: inline-flex;
    align-items: center;
    gap: 0.1875rem;
    margin-inline-start: 0.4375rem;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 500;
    white-space: nowrap;
    vertical-align: 0.0625rem;
  }

  .inside :global(svg) {
    width: 0.875rem;
    height: 0.875rem;
  }

  .barrow {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-width: 0;
    color: var(--muted);
    font-size: 0.75rem;
  }

  /* Taller than the bar it stands by, but no taller a card for it. */
  .post {
    display: inline-flex;
    align-items: center;
    gap: 0.1875rem;
    min-width: 0;
    margin-block: -0.5rem;
  }

  .post svg {
    flex: none;
    width: 0.625rem;
    height: 0.9375rem;
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    color: var(--muted);
    font-size: 0.75rem;
  }

  .meta span {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    min-width: 0;
  }

  /* The ring's blue, as the Ready panel's key has it. */
  .new i {
    flex: none;
    width: 0.625rem;
    height: 0.25rem;
    border-radius: 999px;
    background: var(--fresh);
  }

  .new.lead {
    color: var(--ink);
    font-weight: 600;
  }

  .meta :global(svg) {
    width: 0.8125rem;
    height: 0.8125rem;
  }

  .sub {
    color: var(--muted);
    font-size: 0.8125rem;
  }
</style>
