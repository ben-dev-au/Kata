<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What's ready now: everything due, or with a daily time today's part of
     it, or that nothing is, or a holiday, or how to start. Ready work shows
     the day's ring for the whole library with its key (decisions 131 and
     167), and under it how far every card has got, the key to the decks'
     bars (decision 169), in a tray sunk into the page (decision 134). -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import type { DeckSummary, Today, Waiting } from "../core/api";
  import { notSavedYet, SAVING_FIRST } from "../nav/answers-waiting";
  import { useApp } from "../nav/context";
  import Icon from "../nav/Icon.svelte";
  import type { MainNumber } from "./card";
  import DayRing from "./DayRing.svelte";
  import LibraryProgress from "./LibraryProgress.svelte";
  import { holidayLine, PER_MINUTE, readyAll, todayMinutes, todayReady } from "./ready";

  interface Props {
    decks: readonly DeckSummary[];
    /** What today offers, once read; `null` until then, or when it couldn't be. */
    today: Today | null;
    /** Answers that can't be saved yet, while today's offer waits for them; `null` when none wait. */
    waiting?: Waiting | null;
    /** Try again, while answers wait. */
    onretry?: () => void;
    /** Shown beside the words when there are no decks: the New control. */
    children?: Snippet;
    /** Cards or minutes in the ring (decision 128). */
    main?: MainNumber;
    /** With no decks: what sync is doing about it, or where they are, said in place of "No decks yet". */
    joining?: string | null;
  }


  const { decks, today, waiting = null, onretry, children, main = "cards", joining = null }: Props = $props();
  const { review } = useApp();
  const n = (count: number) => count.toLocaleString("en-AU");
  // Cards due (as Browse's due filter counts them) and the new cards
  // Review due takes today; the time is for every prompt they ask, since a
  // reversed card is asked both ways.
  const ready = $derived(readyAll(decks));
  const due = $derived(ready.cards);
  const prompts = $derived(ready.prompts);
  const minutes = $derived(Math.max(1, Math.round(prompts / PER_MINUTE)));
  /** With a daily time (and not on a holiday): today's part of what's due. */
  const limited = $derived(today !== null && today.budgetMs !== null && today.holidayUntil === null ? today : null);
  const offer = $derived(limited ? todayReady(limited) : null);
  const offerMinutes = $derived(limited ? todayMinutes(limited) : 0);
  const done = $derived(decks.reduce((sum, d) => sum + d.reviewedToday, 0));
  const fresh = $derived(decks.reduce((sum, d) => sum + d.startedCards + d.newTaken, 0));
  /** What the ring and key show: done today, then today's new and due cards, and about how long they take. */
  const day = $derived.by(() => {
    if (limited && offer && offer.cards > 0) {
      const newCards = Math.min(offer.cards, limited.offeredNewCards);
      return { fresh: newCards, due: offer.cards - newCards, cards: offer.cards, minutes: offerMinutes };
    }
    return { fresh, due: due - fresh, cards: due, minutes };
  });
  /** Whether ready work shows: the branches below, in their order. */
  const showDay = $derived(decks.length > 0 && waiting === null && !(today !== null && today.holidayUntil !== null) && ((limited !== null && offer !== null && offer.cards > 0) || (due > 0 && !limited)));
  const words = $derived(`${n(day.cards)} to do today: ${n(day.due)} due and ${n(day.fresh)} new, about ${String(day.minutes)} min, ${n(done)} done today`);
</script>

{#snippet readyDay(limit: boolean)}
  <div class="what" data-ready-day data-cards={day.cards} data-limited={limit || undefined}>
    <DayRing large {done} fresh={day.fresh} due={day.due} left={main === "minutes" ? day.minutes : day.cards} under={main === "minutes" ? "min" : "to do"} />
    <div class="sum" aria-hidden="true">
      <ul class="keys">
        <li data-key="done"><i class="done"></i><b>{n(done)}</b><span>done today</span></li>
        <li data-key="new"><i class="fresh"></i><b>{n(day.fresh)}</b><span>new</span></li>
        <li data-key="due"><i class="due"></i><b>{n(day.due)}</b><span>due</span></li>
      </ul>
      <span class="sumline"></span>
      {#if main === "minutes"}
        <span class="time" data-ready-time><b>{n(day.cards)}</b> <span>{day.cards === 1 ? "card" : "cards"}</span></span>
      {:else}
        <span class="time" data-ready-time><Icon name="clock" /><b>{day.minutes}</b> <span>min</span></span>
      {/if}
    </div>
  </div>
  <span class="divide" aria-hidden="true"></span>
  <div class="act">
    <button class="go" data-review-open onclick={(e) => review.open(e.currentTarget)}>Review all</button>
  </div>
{/snippet}

<section class="tray" data-ready aria-label={showDay ? words : undefined}>
  <div class="bar" class:day={showDay}>
    {#if decks.length === 0 && joining !== null}
      <p class="big" data-joining>{joining}</p>
      {@render children?.()}
    {:else if decks.length === 0}
      <p class="big">No decks yet. Add one to start.</p>
      {@render children?.()}
    {:else if waiting !== null}
      <div data-answers-waiting>
        <span class="big">{SAVING_FIRST}</span>
        <span class="more">{notSavedYet(waiting)}</span>
      </div>
      <button class="go quiet" onclick={() => onretry?.()}>Try again</button>
    {:else if today !== null && today.holidayUntil !== null}
      <div data-holiday>
        <span class="big">{holidayLine(today.holidayUntil, today.day.localDay)}</span>
        <span class="more">Nothing is asked until you're back.</span>
      </div>
    {:else if limited && offer && offer.cards > 0}
      {@render readyDay(true)}
    {:else if limited && limited.minutesLeft === 0 && due > 0}
      <div data-time-used>
        <span class="big">That's today's time</span>
        <span class="more">Your {Math.round((limited.budgetMs ?? 0) / 60_000)} minutes are done. Keep going if you like.</span>
      </div>
      <button class="go quiet" data-keep-going onclick={(e) => review.open(e.currentTarget, "flip", { kind: "all" }, "allDue")}>Keep going</button>
    {:else if due > 0 && !limited}
      {@render readyDay(false)}
    {:else}
      <div>
        <span class="big">Nothing due</span>
        <span class="more">Your decks are resting.</span>
      </div>
    {/if}
  </div>
  <!-- Not while answers wait: its counts would leave them out. -->
  {#if waiting === null}<LibraryProgress {decks} />{/if}
</section>

<style>
  /* A tray sunk into the page, not one more pile (decision 134). */
  .tray {
    --edge: 1.25rem;
    container-type: inline-size;
    margin-top: var(--space-part);
    border-radius: 12px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--rule);
  }

  :global(.wide) .tray {
    --edge: 1.5rem;
  }

  .bar {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    padding: var(--edge);
  }

  /* What is seen is spaced evenly, the room at each end of a column the
     same as between its parts, and Review all in the middle of its own.
     Laid out by the room the tray has at
     the text size in use: narrow, the key fills the room beside the ring
     and Review all the foot; wider, Review all sits past a line; with room
     for it all, each number stands over its word and all run across. */
  .bar.day {
    grid-template-columns: minmax(0, 1fr);
    align-items: stretch;
    gap: var(--edge);
    padding: var(--edge);
  }

  /* At large text sizes the key goes under the ring. */
  .what {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-evenly;
    align-items: center;
    gap: var(--edge);
    min-width: 0;
  }

  .sum {
    display: grid;
    gap: 0.5rem;
    min-width: min-content;
    font-size: 0.9375rem;
    font-variant-numeric: tabular-nums;
  }

  .keys {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
    gap: 0.5rem 0.625rem;
    align-items: center;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .keys li {
    display: contents;
    white-space: nowrap;
  }

  .keys i {
    flex: none;
    width: 0.875rem;
    height: 0.3125rem;
    border-radius: 999px;
  }

  .keys i.done {
    background: var(--spent);
  }

  .keys i.fresh {
    background: var(--fresh);
  }

  .keys i.due {
    background: var(--due);
  }

  .keys b {
    font-weight: 600;
    text-align: end;
  }

  .sum span {
    color: var(--muted);
  }

  .sumline {
    height: 1px;
    background: var(--rule);
  }

  .time {
    display: inline-flex;
    align-items: center;
    gap: 0.3125rem;
    color: var(--muted);
  }

  .time b {
    font-weight: inherit;
  }

  .time :global(svg) {
    width: 1rem;
    height: 1rem;
  }

  .act {
    display: grid;
    align-items: center;
  }

  .divide {
    display: none;
    width: 1px;
    margin-block: calc(-1 * var(--edge));
    background: var(--rule);
  }

  @container (min-width: 32rem) {
    .bar.day {
      grid-template-columns: minmax(0, 1fr) auto auto;
    }

    .divide {
      display: block;
    }
  }

  @container (min-width: 42rem) {
    .bar.day {
      display: flex;
      align-items: center;
      justify-content: space-evenly;
    }

    .what,
    .sum,
    .keys {
      display: contents;
    }

    .divide {
      align-self: stretch;
    }

    .keys li,
    .time {
      display: grid;
      grid-template-columns: auto 1fr;
      align-items: center;
      gap: 0.125rem 0.4375rem;
      font-size: 0.9375rem;
      font-variant-numeric: tabular-nums;
    }

    /* Less the clock's own margin on each side. */
    .time {
      column-gap: 0.1875rem;
    }

    .time :global(svg) {
      transform: translateX(-0.125rem);
    }

    .sum b {
      grid-row: 1;
      grid-column: 1 / -1;
      color: var(--ink);
      font-size: 1.375rem;
      font-weight: 700;
      line-height: 1.2;
      text-align: start;
    }

    .sumline {
      width: 1px;
      height: 2.75rem;
    }
  }

  .big {
    display: block;
    margin: 0;
    font-size: 1.25rem;
    font-weight: 700;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }

  .more {
    display: block;
    color: var(--muted);
    font-size: 0.84375rem;
  }

  .go.quiet {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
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

  :global(.wide) .big {
    font-size: 1.375rem;
  }
</style>
