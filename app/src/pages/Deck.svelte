<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck: its figures, ways to study it, its cards, and its progress. -->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import { isGone, answersWaiting, type Ask, type BrowseRow, type StudyMode, type Today, type Waiting } from "../core/api";
  import { notSavedYet, SAVING_FIRST } from "../nav/answers-waiting";
  import CardList from "../list/CardList.svelte";
  import { askedSort } from "../list/card-sort";
  import { asked as askedFor, chosen, cleared, NO_FILTER, type CardFilter } from "../list/filter";
  import { filterDecksIn } from "../list/filter-decks";
  import ListTools from "../list/ListTools.svelte";
  import { listOf } from "../list/pages";
  import { searchedText } from "../list/searched.svelte";
  import SearchField from "../list/SearchField.svelte";
  import Icon from "../nav/Icon.svelte";
  import { ALL_SUSPENDED, whyNot, type Reasons } from "../review/suits";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import { covered } from "../nav/covered";
  import { allSuspended, readyIn, reviewDueLine } from "../home/ready";
  import PageHead from "./PageHead.svelte";
  import AskDialog, { type Answer } from "../names/AskDialog.svelte";
  import DeckPath from "../names/DeckPath.svelte";
  import MoveDialog from "../names/MoveDialog.svelte";
  import { dayText } from "../home/card";
  import ChooseRow from "../home/ChooseRow.svelte";
  import ChosenBar from "../home/ChosenBar.svelte";
  import { Choosing } from "../home/choosing.svelte";
  import StackTree from "../home/StackTree.svelte";
  import { buildTree, decksInside, findNode, idsIn, sortTree, wholeDeck } from "../home/tree";
  import { longDate } from "../settings/time";
  import { dayStamp } from "../home/stamp";

  const { params, entryKey }: { params: Params; entryKey: number } = $props();
  const { library, router, review, motion, home, cardLists } = useApp();

  const OTHER_MODES = [
    { key: "typed", label: "Typed answer", says: "Type it, then check." },
    { key: "multiple_choice", label: "Multiple choice", says: "Pick from four." },
    { key: "match", label: "Match", says: "Pair questions and answers." },
    { key: "cram", label: "Cram", says: "Every card, due or not." },
  ] as const;

  const id = (() => params["id"] ?? "")();
  const deck = $derived(library.deck(id));
  const learnDay = $derived(library.date === null ? new Date().toISOString().slice(0, 10) : dayText(library.date));
  /** The decks its tree is drawn from: a hidden deck's are hidden too, so it takes them in. */
  const pool = $derived(deck?.hidden ? [...library.decks, ...library.hiddenDecks] : library.decks);
  /** The deck in the tree: what it and everything inside it hold, and the decks above it. */
  const found = $derived(findNode(buildTree(pool, learnDay), id));
  const totals = $derived(found?.node.totals ?? null);
  /** What the deck and everything inside it hold; nothing while it isn't shown. */
  const held = $derived(totals ?? { dueCards: 0, total: 0, mastered: 0, learning: 0, unreviewed: 0 });
  /** The deck as studying it sees it: everything inside it counts (decision 112). */
  const whole = $derived(found ? wholeDeck(found.node) : deck);
  const above = $derived(found ? found.path.slice(0, -1).map((n) => n.deck) : []);
  const inside = $derived(found ? sortTree(found.node.children, home.sort) : []);
  /** The decks inside being chosen, to move, archive or delete together (decision 194). */
  const choosing = new Choosing(() => inside);
  let chooseRow = $state<ReturnType<typeof ChooseRow>>();
  $effect.pre(() => {
    if (deck?.hidden) chooseRow?.close();
  });
  const collection = $derived(deck?.collection ? (library.collection(deck.collection) ?? null) : null);
  let asking = $state<"move" | "archive" | "delete" | null>(null);
  let asker: HTMLElement | null = null;
  const plural = (count: number, one: string) => `${n(count)} ${one}${count === 1 ? "" : "s"}`;
  /** What archiving this deck takes with it. */
  const takes = $derived.by(() => {
    const decks = found ? decksInside(found.node) : 0;
    const cards = held.total;
    return { decks, cards, words: decks > 0 ? `${plural(decks, "deck")} inside and ${plural(cards, "card")}` : plural(cards, "card") };
  });

  /** What Delete takes, archived decks inside included, read as the question opens. */
  let deleting = $state<{ decks: number; cards: number }>({ decks: 1, cards: 0 });
  const goes = $derived({ decks: deleting.decks - 1, cards: deleting.cards });
  /** The count failed: Delete doesn't ask on a guess, which could leave archived decks out. */
  let countFailed = $state(false);

  /** Counts the asks, so a count that comes after another was made is left. */
  let asks = 0;

  async function ask(what: "move" | "archive" | "delete", from: HTMLElement) {
    asks += 1;
    const mine = asks;
    asker = from;
    countFailed = false;
    restoreFailed = false;
    if (what === "delete") {
      const counted = await library.core.deleteCounts([id]).catch(async (error: unknown) => {
        // The page says so once it's read again.
        if (isGone(error)) await library.settle();
        return null;
      });
      // Asked over another page, it would be there unseen.
      if (mine !== asks || router.current.key !== entryKey || covered(review)) return;
      countFailed = counted === null;
      if (counted === null) return;
      deleting = counted;
    }
    asking = what;
  }

  function asked() {
    asking = null;
    // The deck may be gone: focus then goes to the page Back leads to.
    if (asker?.isConnected) asker.focus();
  }

  /** Back from this page, unless it was left while a write was saving: then nothing else is closed. */
  const leave = () => {
    if (router.current.key === entryKey) router.back();
  };

  async function archive() {
    await library.core.setArchived("deck", id, true);
    await library.settle();
    leave();
  }

  const archiveAnswers: Answer[] = [{ label: "Archive", kind: "go", act: archive }];
  const deleteAnswers: Answer[] = [
    { label: "Archive instead", kind: "quiet", act: archive },
    {
      label: "Delete",
      kind: "danger",
      act: async () => {
        await library.core.deleteDecks([id]);
        await library.settle();
        leave();
      },
    },
  ];
  const n = (count: number) => count.toLocaleString("en-AU");
  /** Whether the card list shows the deck's own cards, not everything inside it (decision 126). */
  let own = $state(false);
  /** What its list is searched for (decision 162). */
  let text = $state("");
  const searched = searchedText(() => text);
  /** What its list is filtered by, until the page is left. */
  let filter = $state.raw<CardFilter>(NO_FILTER);
  const source = $derived(listOf(library.core, { text: searched.text, deck: id, own, ...askedFor(filter), sort: askedSort(cardLists.sort) }));
  /** How many cards its list shows: `null` while a search is on its way. */
  let count = $state<number | null>(null);
  /** What the last search or filter to answer found, and among which cards, kept until the next one answers; `null` with every card listed. */
  let lastFound = $state.raw<{ matches: number; own: boolean } | null>(null);
  $effect(() => {
    const matches = count;
    if (matches === null) return;
    untrack(() => {
      lastFound = searched.text.trim() === "" && !filtered ? null : { matches, own };
    });
  });
  let results = $state<HTMLElement>();
  /** The tallest the list has been as it was searched. The page keeps that, up to a screen, so the field stays put as the list shrinks. */
  let kept = $state(0);

  function typed() {
    kept = Math.max(kept, results?.offsetHeight ?? 0);
  }
  /** Whose cards the room was kept for. */
  let keptFor = false;
  // Measured again just before the list changes: it may have grown since the key was pressed.
  // The deck's own cards and everything inside it are different lists: the room kept for one isn't the other's.
  $effect.pre(() => {
    void [searched.text, filter, cardLists.sort];
    const scope = own;
    untrack(() => {
      if (scope === keptFor) return typed();
      keptFor = scope;
      kept = 0;
    });
  });

  /** Show every card inside, or only the deck's own. */
  function choose(only: boolean) {
    if (only === own) return;
    own = only;
    // Its own cards are all in one deck.
    if (only) filter = cleared(filter, "decks");
    failed = false;
  }

  /** The deck's own cards, as its own counts give them. */
  const ownTotal = $derived(deck?.total ?? 0);
  /** Its list's decks, archived ones inside too, as Browse shows them. */
  const listedTree = $derived(findNode(buildTree([...library.decks, ...library.hiddenDecks], learnDay), id)?.node ?? null);
  /** Every card its list shows: archived decks inside too, as Browse shows them. Studying counts `held`. */
  const browsed = $derived(listedTree?.totals.total ?? held.total);
  const listed = $derived(own ? ownTotal : browsed);
  const spansDecks = $derived((listedTree?.children.length ?? 0) > 0 && !own);
  const filtered = $derived(chosen(filter).length > 0);
  /** A card's deck by name; an archived one says so, as Home doesn't show it. */
  const nameOfDeck = (deckId: string) => {
    const found = library.deck(deckId);
    return found === undefined ? "" : found.hidden && !deck?.hidden ? `${found.name} (archived)` : found.name;
  };
  /** "3 of 120" while searching or filtering: the total is the deck's now, of the cards that search looked through, and never fewer than it found. */
  const matched = $derived.by(() => {
    if (lastFound === null) return null;
    const among = lastFound.own ? ownTotal : browsed;
    return `${n(Math.min(lastFound.matches, among))} of ${n(among)}`;
  });

  /** Restore from the banner: busy while it saves, and saying so if it can't. */
  let restoring = $state(false);
  let restoreFailed = $state(false);

  async function restore() {
    if (restoring) return;
    restoring = true;
    restoreFailed = false;
    try {
      await library.core.setArchived("deck", id, false);
      await library.settle();
    } catch {
      restoreFailed = true;
    } finally {
      restoring = false;
    }
  }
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
    const ids = found ? idsIn(found.node) : new Set([id]);
    return today.byDeck.reduce((sum, [deckId, count]) => (ids.has(deckId) ? sum + count : sum), 0);
  });

  /** With a daily time and a learn-by date coming, this deck's new cards spread over the days before its last days (decision 96). */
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
    const cards = held.total;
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
    return whole && allSuspended(whole) ? ALL_SUSPENDED : reasons?.[mode];
  }

  /** Read the library again, which reads the cards on screen again too. */
  function retry(): void {
    void library.settle();
  }

  const resting = $derived.by(() => {
    if (!whole || held.total === 0) {
      return "Add cards to start.";
    }
    if (allSuspended(whole)) {
      return ALL_SUSPENDED;
    }
    // New prompts the day's slots left out: tomorrow brings more.
    if (whole.new > 0) {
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
    if (why(mode) !== undefined || held.total === 0) {
      shrug(from);
      return;
    }
    study(mode, from);
  }

  function openCard(row: BrowseRow, from: HTMLElement) {
    router.push("card", { id: row.id }, from);
  }

  function part(count: number, total: number): string {
    return `${total > 0 ? ((count / total) * 100).toFixed(2) : "0"}%`;
  }
</script>

{#if deck}
  {@const all = whole ?? deck}
  <PageHead title={deck.name} back />
  <DeckPath
    name={deck.name}
    {collection}
    {above}
    onopencollection={(c, from) => router.push("collection", { id: c ?? "none" }, from)}
    onopendeck={(d, from) => router.push("deck", { id: d }, from)}
  />
  {#if deck.hidden}
    <!-- Kept, but out of Home and review until restored (decision 126). -->
    <div class="banner" data-archived-banner role="status">
      <span class="say"><Icon name="archive" />{deck.archived ? "Archived" : "Inside something archived"}: not offered for review</span>
      {#if deck.archived}<button class="restore" disabled={restoring} onclick={() => void restore()}>Restore</button>{/if}
    </div>
    {#if restoreFailed && deck.archived}<p class="problem" role="alert">Kata couldn't restore it. Try again.</p>{/if}
  {/if}
  <div class="layout">
    <div class="figures">
      <!-- Colour at the summary (decision 125): red asks for attention, green is mastered; a zero is no signal. -->
      <div data-figure="due"><b class:due={held.dueCards > 0}>{n(held.dueCards)}</b><span>due today</span></div>
      <div data-figure="mastered"><b class="mastered">{n(held.mastered)}</b><span>mastered</span></div>
      <div data-figure="cards"><b>{n(held.total)}</b><span>cards</span></div>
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
            <span><b>{n(held.dueCards)} due in all</b><span>{reviewDueLine(all)}.</span></span>
            <Icon name="chevron" />
          </button>
        {:else if share !== null && readyIn(all) > 0}
          <button class="mode" data-mode="review" onclick={(e) => shrug(e.currentTarget)}>
            <span><b>Review today's</b><span>This deck's part of today is done.</span></span>
          </button>
          <button class="mode" data-mode="review-all" onclick={(e) => study("flip", e.currentTarget, "allDue")}>
            <span><b>{n(held.dueCards)} due in all</b><span>{reviewDueLine(all)}.</span></span>
            <Icon name="chevron" />
          </button>
        {:else if readyIn(all) > 0}
          <!-- On a holiday the day offers nothing; a deck opened anyway asks what it has due. -->
          <button class="mode" data-mode="review" onclick={(e) => study("flip", e.currentTarget, (today?.holidayUntil ?? null) === null ? "today" : "allDue")}>
            <span><b>Review due</b><span>Spaced repetition. {reviewDueLine(all)}.</span></span>
            <span class="start">Start</span>
          </button>
        {:else}
          <button class="mode" data-mode="review" disabled={held.total === 0} onclick={(e) => shrug(e.currentTarget)}>
            <span><b>Review due</b><span>{resting}</span></span>
          </button>
        {/if}
        {#each OTHER_MODES as mode (mode.key)}
          {@const reason = why(mode.key)}
          <button
            class="mode"
            data-mode={mode.key}
            disabled={held.total === 0 || reason !== undefined || reasons === null}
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
        <div class="head row-head"><h2 id="progress-{id}">Progress</h2><span>{n(held.total)} cards</span></div>
        <div class="panel">
          <div class="bar" data-bar aria-hidden="true">
            <i data-part class="mastered" style:width={part(held.mastered, held.total)}></i>
            <i data-part class="learning" style:width={part(held.learning, held.total)}></i>
            <i data-part class="new" style:width={part(held.unreviewed, held.total)}></i>
          </div>
          <dl>
            <div><dt><i data-key class="key mastered"></i>Mastered</dt><dd data-count={held.mastered}>{n(held.mastered)}</dd></div>
            <div><dt><i data-key class="key learning"></i>Learning</dt><dd data-count={held.learning}>{n(held.learning)}</dd></div>
            <div><dt><i data-key class="key new"></i>New</dt><dd data-count={held.unreviewed}>{n(held.unreviewed)}</dd></div>
          </dl>
        </div>
      </section>
      <!-- Not beside the same words for the decks chosen. -->
      {#if !choosing.on}<section aria-labelledby="more-{id}">
        <h2 class="head" id="more-{id}">More</h2>
        <div class="modes">
          <button class="mode" data-deck-settings onclick={(e) => router.push("deck-settings", { id }, e.currentTarget)}>
            <span><b>Deck settings</b></span>
            <Icon name="chevron" />
          </button>
          <button class="mode" data-move-deck onclick={(e) => void ask("move", e.currentTarget)}><span><b>Move to</b></span></button>
          {#if !deck.archived}<button class="mode" data-archive-deck onclick={(e) => void ask("archive", e.currentTarget)}><span><b>Archive</b></span></button>{/if}
          <button class="mode" data-delete-deck onclick={(e) => void ask("delete", e.currentTarget)}><span><b>Delete</b></span></button>
        </div>
        {#if countFailed}<p class="problem" data-count-failed role="alert">Kata couldn't count what deleting {deck.name} takes, so it hasn't asked. Try again.</p>{/if}
      </section>{/if}
    </aside>

    {#if inside.length > 0 || choosing.on}
      <section class="inside" data-decks-inside aria-labelledby="inside-{id}">
        <ChooseRow bind:this={chooseRow} {choosing} can={!deck.hidden && found !== null && decksInside(found.node) > 1} under="part">
          <div class="row-head"><h2 id="inside-{id}">Decks inside</h2><span>{n(inside.length)}</span></div>
        </ChooseRow>
        {#if inside.length === 0}<p class="empty">No decks inside now.</p>{/if}
        <StackTree
          nodes={inside}
          main={home.main}
          now={Date.now()}
          depth={0}
          isExpanded={(d) => home.isExpanded(d)}
          ontoggle={(d) => home.toggle(d)}
          onopen={(d, from) => router.push("deck", { id: d }, from)}
          reduced={motion.reduced}
          choosing={choosing.on ? choosing : null}
        />
      </section>
    {/if}

    <section class="cards" aria-labelledby="cards-{id}">
      <div class="head row-head"><h2 id="cards-{id}">Cards</h2><span data-cards-count aria-live="polite">{browsed === 0 ? "none yet" : listed > 0 && !failed && matched !== null ? matched : n(browsed)}</span></div>
      <div class="tools">
        <button class="add" data-add-card onclick={(e) => router.push("editor", { deck: id }, e.currentTarget)}><Icon name="plus" />Add card</button>
        {#if browsed > 0}
          <SearchField label="Search this deck" bind:text oninput={typed} />
        {/if}
      </div>
      {#if browsed > 0}
        {#if inside.length > 0}
          <!-- With decks inside: everything, or this deck's own cards (decision 126). -->
          <div class="scope" role="group" aria-label="Which cards">
            <button data-scope="all" aria-pressed={!own} aria-label="All {n(browsed)} cards, everything inside {deck.name}" onclick={() => choose(false)}><Icon name="stack" />All {n(browsed)}</button>
            <button data-scope="own" aria-pressed={own} aria-label="{deck.name} only, {n(ownTotal)} cards" onclick={() => choose(true)}
              ><Icon name="deck" /><span class="scope-label"><span class="scope-name" dir="auto">{deck.name}</span>&nbsp;only {n(ownTotal)}</span></button
            >
          </div>
        {/if}
        {#if listed > 0}
          <ListTools {filter} onfilter={(next) => (filter = next)} decks={own || listedTree === null ? [] : filterDecksIn(listedTree)} deck={id} />
        {/if}
        {#if failed && listed > 0}
          <div class="failed">
            <div>
              <p data-cards-failed role="alert">Kata couldn't read these cards.</p>
              <p>If trying again doesn't help, close Kata and open it.</p>
            </div>
            <button class="again" onclick={retry}>Try again</button>
          </div>
        {/if}
        {#if listed > 0}
          <div bind:this={results} style:min-height={kept > 0 ? `min(${String(kept)}px, 100dvh)` : undefined}>
            {#if count === 0 && !failed && (filtered || searched.text.trim() !== "")}
              <p class="empty" data-no-matches>{searched.text.trim() === "" ? "No cards match. Try another filter." : filtered ? "No cards match. Try fewer words, or clear the filter." : "No cards match. Try fewer words."}</p>
            {/if}
            <CardList {source} changes={library.changes} label="Cards in {deck.name}" deckName={spansDecks ? nameOfDeck : null} archived={(id) => library.deck(id)?.hidden ?? false} columns={cardLists.columns} order={cardLists.sort} onorder={(order) => (cardLists.sort = order)} onopen={openCard} bind:count bind:failed />
          </div>
        {:else}
          <p class="empty">{deck.name} holds no cards of its own; they're in the decks inside it.</p>
        {/if}
      {:else}
        <p class="empty">This deck is empty. Cards you add will show here.</p>
      {/if}
    </section>
  </div>
  {#if choosing.on}<ChosenBar {choosing} />{/if}
  {#if asking === "move"}
    <MoveDialog
      moving={[deck]}
      decks={library.decks}
      collections={library.collections}
      move={async (parent, into) => {
        await library.core.moveDecks([id], parent, into);
        await library.settle();
        home.reveal(parent === null ? [] : (findNode(buildTree(library.decks, learnDay), parent)?.path.map((p) => p.deck.id) ?? []), id, (parent === null ? into : library.deck(parent)?.collection) ?? "none");
      }}
      create={async (name) => {
        const into = await library.core.moveDecksToNew([id], name);
        await library.settle();
        home.reveal([], id, into);
      }}
      onclose={asked}
    />
  {:else if asking === "archive"}
    <AskDialog title="Archive {deck.name}?" body="It leaves Home and today's reviews. Its {takes.words} are kept, with their history. Restore it any time from Archived." answers={archiveAnswers} onclose={asked} />
  {:else if asking === "delete"}
    <AskDialog
      title={goes.decks > 0 ? `Delete ${deck.name} and everything in it?` : `Delete ${deck.name}?`}
      body="{goes.decks > 0 ? `${plural(goes.decks, "deck")} inside, ${plural(goes.cards, "card")}` : plural(goes.cards, "card")} and their history. It stays in Recently deleted for 30 days.{goes.decks > 0 ? ' To keep a deck inside, move it out first.' : ''}"
      answers={deleteAnswers}
      onclose={asked}
    />
  {/if}
{:else}
  <PageHead title="Deck not found" sub="It may have been deleted on another device." back />
{/if}

<style>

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
    grid-template-areas: "figures" "study" "inside" "side" "cards";
    align-items: start;
  }

  /* Only with room for both (`wide.ts`). */
  :global(.sided) .layout {
    grid-template-columns: minmax(0, 1fr) 18rem;
    grid-template-areas: "figures side" "study side" "inside side" "cards side";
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
    text-align: center;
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
    color: var(--due);
  }

  .problem {
    margin: 0.5rem 0 0;
    color: var(--danger);
    font-size: 0.875rem;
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

  .banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 1rem;
    margin: 0 0 1rem;
    padding: 0.75rem 1rem;
    border-radius: var(--radius);
    background: var(--sunk);
    font-size: 0.875rem;
  }

  .banner .say {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
  }

  .banner .say :global(.icon) {
    color: var(--muted);
  }

  .restore {
    min-height: 2.5rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-weight: 500;
    cursor: pointer;
  }

  .scope {
    display: inline-flex;
    max-width: 100%;
    margin: 0 0 0.75rem;
    padding: 2px;
    border-radius: 999px;
    background: var(--sunk);
  }

  .scope button {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    min-width: 0;
    min-height: 1.875rem;
    padding: 0 0.7rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 0.8125rem;
    cursor: pointer;
  }

  /* A taller target than it looks. */
  .scope button::after {
    content: "";
    position: absolute;
    inset: -0.4375rem 0;
  }

  .scope button[aria-pressed="true"] {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font-weight: 500;
  }

  .scope :global(.icon) {
    width: 1rem;
    height: 1rem;
  }

  .scope-label {
    display: inline-flex;
    min-width: 0;
    white-space: nowrap;
  }

  .scope-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .cards {
    grid-area: cards;
  }

  .inside {
    grid-area: inside;
    min-width: 0;
  }

  .inside .row-head {
    flex: 1;
  }

  .head {
    margin: var(--space-part) 0 var(--space-head);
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

  :global(.sided) .side > section:first-child .head {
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
    padding: var(--space-pad);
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

  /* Blue is new wherever a bar shows it (decision 132). */
  .bar .new,
  .key.new {
    background: var(--fresh);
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
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
  }

  /* The search takes its own line before there is no room to type in it. */
  .tools > :global(.search) {
    flex-basis: 9rem;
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

  .empty {
    margin: 0;
    padding: var(--space-pad);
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
