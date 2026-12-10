<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What's ready now: everything due, or with a daily time today's part of
     it, or that nothing is, or a holiday, or how to start. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import type { DeckSummary, Today, Waiting } from "../core/api";
  import { notSavedYet, SAVING_FIRST } from "../nav/answers-waiting";
  import { useApp } from "../nav/context";
  import { holidayLine, PER_MINUTE, readyAll, todayMinutes, todayReady } from "./ready";

  interface Props {
    decks: readonly DeckSummary[];
    /** What today offers, once read; `null` until then, or when it couldn't be. */
    today: Today | null;
    /** Answers that can't be saved yet, while today's offer waits for them; `null` when none wait. */
    waiting?: Waiting | null;
    /** Try again, while answers wait. */
    onretry?: () => void;
    /** Today's local day (days since 1970). */
    localDay: number;
    /** Shown beside the words when there are no decks: the New control. */
    children?: Snippet;
  }


  const { decks, today, waiting = null, onretry, localDay, children }: Props = $props();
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
  /** With a daily time (and not on a holiday): today's part of what's due. */
  const limited = $derived(today !== null && today.budgetMs !== null && today.holidayUntil === null ? today : null);
  const offer = $derived(limited ? todayReady(limited) : null);
  const offerMinutes = $derived(limited ? todayMinutes(limited) : 0);
</script>

<div class="bar" data-ready>
  {#if decks.length === 0}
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
      <span class="big">{holidayLine(today.holidayUntil, localDay)}</span>
      <span class="more">Nothing is asked until you're back.</span>
    </div>
  {:else if limited && offer && offer.cards > 0}
    <div>
      <span class="label">Ready to review</span>
      <span class="big mono">{n(offer.cards)} {offer.cards === 1 ? "card" : "cards"}</span>
      <span class="more" data-ready-time>About {offerMinutes} {offerMinutes === 1 ? "minute" : "minutes"}, from {offer.from} {offer.from === 1 ? "deck" : "decks"}</span>
    </div>
    <button class="go" data-review-open onclick={(e) => review.open(e.currentTarget)}>Review all</button>
  {:else if limited && limited.minutesLeft === 0 && due > 0}
    <div data-time-used>
      <span class="big">That's today's time</span>
      <span class="more">Your {Math.round((limited.budgetMs ?? 0) / 60_000)} minutes are done. Keep going if you like.</span>
    </div>
    <button class="go quiet" data-keep-going onclick={(e) => review.open(e.currentTarget, "flip", { kind: "all" }, "allDue")}>Keep going</button>
  {:else if due > 0 && !limited}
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

  .go.quiet {
    background: var(--sunk);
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

  :global(.wide) .bar {
    padding: 1rem 1rem 1rem 1.25rem;
  }

  :global(.wide) .big {
    font-size: 1.375rem;
  }
</style>
