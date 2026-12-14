<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck: its figures, ways to study it, its cards, and its progress. -->
<script lang="ts">
  import { tick } from "svelte";
  import { answersWaiting, type Ask, type BrowseRow, type StudyMode, type Today, type Waiting } from "../core/api";
  import { notSavedYet, SAVING_FIRST } from "../nav/answers-waiting";
  import CardList from "../list/CardList.svelte";
  import { listOf } from "../list/pages";
  import Icon from "../nav/Icon.svelte";
  import { ALL_SUSPENDED, whyNot, type Reasons } from "../review/suits";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import { allSuspended, readyIn, reviewDueLine } from "../home/ready";
  import PageHead from "./PageHead.svelte";
  import { longDate } from "../settings/time";
  import { dayStamp } from "../home/stamp";

  const { params, entryKey }: { params: Params; entryKey: number } = $props();
  const { library, router, review, motion, browse } = useApp();

  const OTHER_MODES = [
    { key: "typed", label: "Typed answer", says: "Type it, then check." },
    { key: "multiple_choice", label: "Multiple choice", says: "Pick from four." },
    { key: "match", label: "Match", says: "Pair questions and answers." },
    { key: "cram", label: "Cram", says: "Every card, due or not." },
  ] as const;

  const id = (() => params["id"] ?? "")();
  const deck = $derived(library.deck(id));
  const collection = $derived(deck?.collection ? (library.collection(deck.collection)?.name ?? "No collection") : "No collection");
  const n = (count: number) => count.toLocaleString("en-AU");
  const source = listOf(library.core, { text: "", state: null, deck: id });
  let failed = $state(false);
  /** Why a practice mode can't open on this deck, read again whenever the library changes; `null` until first known. */
  let reasons = $state<Reasons | null>(null);
  /** The check under way, which a mode pressed meanwhile waits for. */
  let checking: Promise<Reasons> | null = null;

  /** Today's offer, read again whenever the library changes; `null` until read, or when it couldn't be. */
  let today = $state<Today | null>(null);
  /** Answers that can't be saved yet, while today's offer waits for them. */
  let waiting = $state.raw<Waiting | null>(null);
  let todayReads = 0;

  $effect(() => {
    void library.changes;
    const read = ++todayReads;
    library.core.today(library.day).then(
      (found) => {
        if (read === todayReads) {
          today = found;
          waiting = null;
        }
      },
      (error: unknown) => {
        if (read === todayReads) {
          today = null;
          waiting = answersWaiting(error);
        }
      },
    );
  });

  /** Try again: save the answers waiting, then read everything again. */
  async function saveThenRead() {
    await library.core.retryWrites().catch(() => undefined);
    await library.settle();
  }

  /** With a daily time, this deck's part of today's offer (decision 94); `null` without one. */
  const share = $derived.by(() => {
    if (!today || today.budgetMs === null || today.holidayUntil !== null) {
      return null;
    }
    return today.byDeck.find(([deckId]) => deckId === id)?.[1] ?? 0;
  });

  /** With a daily time and an assessment coming, this deck's new cards spread over the days before its last days (decision 96). */
  const plan = $derived(today?.plans.find((p) => p.deck === id) ?? null);

  // Review due is drawn afresh as its state changes (the saving note, the
  // share due): one that had focus gives it to the one drawn in its place,
  // so focus never drops to the page.
  let modes: HTMLElement | undefined = $state();
  let reviewFocused = false;
  $effect.pre(() => {
    void [waiting, share];
    reviewFocused = modes?.querySelector("[data-mode=review]") === document.activeElement;
  });
  $effect(() => {
    void [waiting, share];
    if (reviewFocused && document.activeElement === document.body) {
      modes?.querySelector<HTMLElement>("[data-mode=review]")?.focus();
    }
  });

  /** The plan takes more than today's time. */
  const over = $derived(plan !== null && today !== null && today.budgetMs !== null && plan.minutesADay * 60_000 > today.budgetMs);

  /** Checks started, and the newest whose answer is shown: an older answer never overwrites a newer one. */
  let started = 0;
  let answered = 0;

  $effect(() => {
    void library.changes;
    const cards = deck?.total ?? 0;
    started += 1;
    const n = started;
    if (cards === 0) {
      answered = n;
      reasons = {};
      checking = null;
      return;
    }
    // Any answer newer than the one shown lands, so a burst of changes faster
    // than a check still settles each mode. The promise settles once its
    // answer is written, so a mode waiting on it reads that answer.
    const check: Promise<Reasons> = whyNot(library.core, id, library.day).then(
      (found) => {
        if (n > answered) {
          answered = n;
          reasons = found;
        }
        return found;
      },
      () => {
        // Unknown: let the modes be tried; a mode with nothing to ask says so.
        if (n > answered) {
          answered = n;
          reasons = {};
        }
        return {};
      },
    );
    checking = check;
    void check.finally(() => {
      if (checking === check) {
        checking = null;
      }
    });
  });

  /** Why `mode` can't open, as far as is known now. */
  function why(mode: StudyMode): string | undefined {
    return deck && allSuspended(deck) ? ALL_SUSPENDED : reasons?.[mode];
  }

  /** Read the library again, which reads the cards on screen again too. */
  function retry(): void {
    void library.settle();
  }

  const resting = $derived.by(() => {
    if (!deck || deck.total === 0) {
      return "Add cards to start.";
    }
    if (allSuspended(deck)) {
      return ALL_SUSPENDED;
    }
    // New prompts the day's slots left out: tomorrow brings more.
    if (deck.new > 0) {
      return "Nothing due. More new cards tomorrow.";
    }
    return "Nothing due. Your deck is resting.";
  });

  function shrug(row: HTMLElement) {
    if (!motion.reduced) {
      row.animate(
        [{ transform: "none" }, { transform: "translateX(-6px)" }, { transform: "translateX(5px)" }, { transform: "translateX(-3px)" }, { transform: "none" }],
        { duration: 200, easing: "ease-out" },
      );
    }
  }

  function study(mode: StudyMode, from: HTMLElement, ask: Ask = "today") {
    if (deck) {
      review.open(from, mode, { kind: "deck", deck: deck.id }, ask);
    }
  }


  /** Open a practice mode, once the newest check under way says it has something to ask. */
  async function practise(mode: StudyMode, from: HTMLElement) {
    let waited: Promise<Reasons> | null = null;
    while (checking !== null && checking !== waited) {
      waited = checking;
      await waited;
      // A change that landed meanwhile starts its own check at the next flush.
      await tick();
    }
    if (waited === null) {
      study(mode, from);
      return;
    }
    // Left, covered by another page, or another mode opened meanwhile: this press is over.
    if (router.current.key !== entryKey || review.isOpen || !from.isConnected) {
      return;
    }
    if (why(mode) !== undefined || (deck?.total ?? 0) === 0) {
      shrug(from);
      return;
    }
    study(mode, from);
  }

  function searchDeck() {
    browse.onlyDeck(id);
    router.go("browse");
  }

  function openCard(row: BrowseRow, from: HTMLElement) {
    router.push("card", { id: row.id }, from);
  }

  function part(count: number, total: number): string {
    return `${total > 0 ? ((count / total) * 100).toFixed(2) : "0"}%`;
  }
</script>

{#if deck}
  <PageHead title={deck.name} back />
  <p class="collection" data-deck-collection dir="auto">{collection}</p>
  <div class="layout">
    <div class="figures">
      <!-- Colour at the summary (decision 125): red asks for attention, green is mastered; a zero is no signal. -->
      <div data-figure="due"><b class:due={deck.dueCards > 0}>{n(deck.dueCards)}</b><span>due today</span></div>
      <div data-figure="mastered"><b class="mastered">{n(deck.mastered)}</b><span>mastered</span></div>
      <div data-figure="cards"><b>{n(deck.total)}</b><span>cards</span></div>
    </div>

    <section class="study" data-study aria-labelledby="study-{id}">
      <h2 class="head" id="study-{id}">Study</h2>
      {#if plan}
        <!-- Minutes a day and a date stamp (decision 126 b); the sentence is what a screen reader reads. -->
        <p class="plan" data-plan>
          <span class="sr">About {n(plan.minutesADay)} {plan.minutesADay === 1 ? "minute" : "minutes"} a day learns its new cards by {longDate(plan.until)}.{over ? " That's more than your daily time." : ""}</span>
          <span class="chip" aria-hidden="true"><Icon name="clock" />{n(plan.minutesADay)} min a day</span>
          <span class="chip" aria-hidden="true">learns its new cards by <span class="datestamp" data-plan-date>{dayStamp(plan.until)}</span></span>
          {#if over}<span class="over" aria-hidden="true">More than your daily time.</span>{/if}
        </p>
      {/if}
      <div class="modes" bind:this={modes}>
        {#if waiting !== null}
          <!-- Today's offer waits for them: what's due, read now, would count them again. -->
          <button class="mode" data-mode="review" data-answers-waiting onclick={() => void saveThenRead()}>
            <span><b>{SAVING_FIRST}</b><span>{notSavedYet(waiting)}</span></span>
            <span class="start">Try again</span>
          </button>
        {:else if share !== null && share > 0}
          <button class="mode" data-mode="review" onclick={(e) => study("flip", e.currentTarget)}>
            <span><b>Review today's {n(share)}</b><span>This deck's part of your daily time.</span></span>
            <span class="start">Start</span>
          </button>
          <button class="mode" data-mode="review-all" onclick={(e) => study("flip", e.currentTarget, "allDue")}>
            <span><b>{n(deck.dueCards)} due in all</b><span>{reviewDueLine(deck)}.</span></span>
            <Icon name="chevron" />
          </button>
        {:else if share !== null && readyIn(deck) > 0}
          <button class="mode" data-mode="review" onclick={(e) => shrug(e.currentTarget)}>
            <span><b>Review today's</b><span>This deck's part of today is done.</span></span>
          </button>
          <button class="mode" data-mode="review-all" onclick={(e) => study("flip", e.currentTarget, "allDue")}>
            <span><b>{n(deck.dueCards)} due in all</b><span>{reviewDueLine(deck)}.</span></span>
            <Icon name="chevron" />
          </button>
        {:else if readyIn(deck) > 0}
          <!-- On a holiday the day offers nothing; a deck opened anyway asks what it has due. -->
          <button class="mode" data-mode="review" onclick={(e) => study("flip", e.currentTarget, (today?.holidayUntil ?? null) === null ? "today" : "allDue")}>
            <span><b>Review due</b><span>Spaced repetition. {reviewDueLine(deck)}.</span></span>
            <span class="start">Start</span>
          </button>
        {:else}
          <button class="mode" data-mode="review" disabled={deck.total === 0} onclick={(e) => shrug(e.currentTarget)}>
            <span><b>Review due</b><span>{resting}</span></span>
          </button>
        {/if}
        {#each OTHER_MODES as mode (mode.key)}
          {@const reason = why(mode.key)}
          <button
            class="mode"
            data-mode={mode.key}
            disabled={deck.total === 0 || reason !== undefined || reasons === null}
            onclick={(e) => void practise(mode.key, e.currentTarget)}
          >
            <span><b>{mode.label}</b><span>{reason ?? mode.says}</span></span>
            <Icon name="chevron" />
          </button>
        {/each}
      </div>
    </section>

    <aside class="side">
      <section data-progress aria-labelledby="progress-{id}">
        <div class="head row-head"><h2 id="progress-{id}">Progress</h2><span>{n(deck.total)} cards</span></div>
        <div class="panel">
          <div class="bar" data-bar aria-hidden="true">
            <i data-part class="mastered" style:width={part(deck.mastered, deck.total)}></i>
            <i data-part class="learning" style:width={part(deck.learning, deck.total)}></i>
            <i data-part class="new" style:width={part(deck.unreviewed, deck.total)}></i>
          </div>
          <dl>
            <div><dt><i data-key class="key mastered"></i>Mastered</dt><dd data-count={deck.mastered}>{n(deck.mastered)}</dd></div>
            <div><dt><i data-key class="key learning"></i>Learning</dt><dd data-count={deck.learning}>{n(deck.learning)}</dd></div>
            <div><dt><i data-key class="key new"></i>New</dt><dd data-count={deck.unreviewed}>{n(deck.unreviewed)}</dd></div>
          </dl>
        </div>
      </section>
      <section aria-labelledby="more-{id}">
        <h2 class="head" id="more-{id}">More</h2>
        <div class="modes">
          <button class="mode" data-deck-settings onclick={(e) => router.push("deck-settings", { id }, e.currentTarget)}>
            <span><b>Deck settings</b></span>
            <Icon name="chevron" />
          </button>
        </div>
      </section>
    </aside>

    <section class="cards" aria-labelledby="cards-{id}">
      <div class="head row-head"><h2 id="cards-{id}">Cards</h2><span>{deck.total === 0 ? "none yet" : n(deck.total)}</span></div>
      <div class="tools">
        <button class="add" data-add-card onclick={(e) => router.push("editor", { deck: id }, e.currentTarget)}><Icon name="plus" />Add card</button>
        {#if deck.total > 0}
          <button class="search" onclick={searchDeck}><Icon name="search" />Search this deck</button>
        {/if}
      </div>
      {#if deck.total > 0}
        {#if failed}
          <div class="failed">
            <p data-cards-failed role="alert">Kata couldn't read these cards.</p>
            <button class="again" onclick={retry}>Try again</button>
          </div>
        {/if}
        <CardList {source} changes={library.changes} label="Cards in {deck.name}" onopen={openCard} bind:failed />
      {:else}
        <p class="empty">This deck is empty. Cards you add will show here.</p>
      {/if}
    </section>
  </div>
{:else}
  <PageHead title="Deck not found" sub="It may have been deleted on another device." back />
{/if}

<style>
  .collection {
    margin: -1rem 0 1rem;
    color: var(--muted);
    font-size: 0.90625rem;
    overflow-wrap: anywhere;
  }

  .plan {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin: 0 0 0.75rem;
    font-size: 0.84375rem;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 1.875rem;
    padding: 0 0.75rem;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .chip :global(.icon) {
    width: 1rem;
    height: 1rem;
    color: var(--muted);
  }

  /* A date is reference, not a signal: muted ink (decision 125). */
  .datestamp {
    padding: 0 0.375rem;
    border: 1.5px solid currentColor;
    border-radius: 4px;
    color: var(--muted);
    font-family: var(--font-mono);
    font-weight: 500;
    font-size: 0.75rem;
    letter-spacing: 0.06em;
  }

  .over {
    color: var(--muted);
  }

  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    grid-template-areas: "figures" "study" "side" "cards";
    align-items: start;
  }

  :global(.wide) .layout {
    grid-template-columns: minmax(0, 1fr) 18rem;
    grid-template-areas: "figures side" "study side" "cards side";
    column-gap: 2rem;
  }

  .figures {
    grid-area: figures;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .figures div {
    padding: 0.6875rem 0.875rem;
    box-shadow: inset 1px 0 0 var(--rule);
    min-width: 0;
  }

  .figures div:first-child {
    box-shadow: none;
  }

  .figures b {
    display: block;
    font-size: 1.375rem;
    line-height: 1.15;
    font-variant-numeric: tabular-nums;
  }

  .figures span {
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .figures .due {
    color: var(--danger);
  }

  .figures .mastered {
    color: var(--done);
  }

  .study {
    grid-area: study;
  }

  .side {
    grid-area: side;
  }

  .cards {
    grid-area: cards;
  }

  .head {
    margin: 1.625rem 0 0.75rem;
    padding-bottom: 0.5rem;
    box-shadow: inset 0 -1px 0 var(--rule);
    font-size: 1.0625rem;
    font-weight: 700;
  }

  .row-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.625rem;
  }

  .row-head h2 {
    margin: 0;
    font-size: inherit;
  }

  .row-head span {
    color: var(--muted);
    font-size: 0.84375rem;
    font-weight: 400;
  }

  :global(.wide) .side > section:first-child .head {
    margin-top: 0;
  }

  .modes,
  .panel {
    display: grid;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  .mode {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    column-gap: 0.75rem;
    min-height: 3.5rem;
    padding: 0.75rem 0.875rem;
    border: 0;
    background: none;
    box-shadow: inset 0 1px 0 var(--rule);
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: pointer;
  }

  .mode:first-child {
    box-shadow: none;
  }

  .mode:disabled {
    cursor: default;
  }

  .mode:disabled b {
    color: var(--muted);
  }

  .mode b {
    display: block;
    font-size: 0.9375rem;
    font-weight: 600;
    line-height: 1.3;
  }

  .mode span span {
    display: block;
    color: var(--muted);
    font-size: 0.8125rem;
    line-height: 1.35;
  }

  .mode :global(.icon) {
    color: var(--muted);
  }

  .start {
    padding: 0.5rem 1rem;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font-weight: 600;
    font-size: 0.875rem;
  }

  .panel {
    padding: 0.875rem 1rem;
  }

  .bar {
    display: flex;
    height: 0.5rem;
    border-radius: 0.25rem;
    background: var(--sunk);
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
  }

  .bar .mastered {
    background: var(--done);
  }

  .bar .learning {
    background: var(--learn);
  }

  .bar .new,
  .key.new {
    background: var(--line);
  }

  .key {
    display: inline-block;
    width: 0.5rem;
    height: 0.5rem;
    margin-right: 0.4375rem;
    border-radius: 999px;
    vertical-align: 0.0625rem;
  }

  .key.mastered {
    background: var(--done);
  }

  .key.learning {
    background: var(--learn);
  }

  dl {
    display: grid;
    gap: 0.375rem;
    margin: 0.75rem 0 0;
    font-size: 0.84375rem;
  }

  dl div {
    display: flex;
    justify-content: space-between;
  }

  dt {
    color: var(--muted);
  }

  dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }

  .failed {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    margin-bottom: 0.75rem;
    color: var(--muted);
    font-size: 0.9375rem;
  }

  .failed p {
    margin: 0;
  }

  .again {
    min-height: 2.75rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: inherit;
    font: inherit;
    cursor: pointer;
  }

  .tools {
    display: flex;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
  }

  .add {
    display: flex;
    flex: none;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.75rem;
    padding: 0 1rem 0 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font: inherit;
    font-size: 0.9375rem;
    font-weight: 600;
    cursor: pointer;
  }

  .search {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    flex: 1;
    min-width: 0;
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--muted);
    font: inherit;
    font-size: 0.9375rem;
    cursor: pointer;
  }

  .empty {
    margin: 0;
    padding: 0.875rem 1rem;
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
  }

  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
