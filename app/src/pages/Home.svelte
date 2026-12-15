<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Home: today's date, what's ready, and every deck as a stack, by collection, sorted as chosen on this device. -->
<script lang="ts">
  import { tick } from "svelte";
  import { answersWaiting, isGone, type DeckSummary, type Today, type Waiting } from "../core/api";
  import CatchingUp from "../home/CatchingUp.svelte";
  import DateStamp from "../home/DateStamp.svelte";
  import Joining from "../home/Joining.svelte";
  import { dayText } from "../home/card";
  import NewMenu, { type NewKind } from "../home/NewMenu.svelte";
  import ReadyBar from "../home/ReadyBar.svelte";
  import SortControl from "../home/SortControl.svelte";
  import DeckTable from "../home/DeckTable.svelte";
  import StackTree from "../home/StackTree.svelte";
  import { buildTree, sortTree, type TreeNode } from "../home/tree";
  import ViewToggle from "../home/ViewToggle.svelte";
  import NameDialog from "../names/NameDialog.svelte";
  import { useApp } from "../nav/context";
  import { calendarDate } from "../nav/day";
  import { focusIfLost, pageTitle } from "../nav/stray-focus";

  interface Group {
    readonly key: string;
    readonly name: string;
    readonly decks: readonly DeckSummary[];
    /** Its top decks, each with what is inside it, in the chosen order. */
    readonly tops: readonly TreeNode[];
  }

  const { router, library, home, motion } = useApp();
  /** The day the learn-by dates are read against, and the time the next review is told from. */
  const learnDay = $derived(library.date === null ? new Date().toISOString().slice(0, 10) : dayText(library.date));
  const now = $derived.by(() => {
    void library.changes;
    return Date.now();
  });
  const tree = $derived(buildTree(library.decks, learnDay));

  const groups: Group[] = $derived.by(() => {
    const group = (key: string, name: string, decks: readonly DeckSummary[]): Group => {
      const top = (collection: string | null) => tree.filter((node) => node.deck.collection === collection);
      return { key, name, decks, tops: sortTree(top(key === "none" ? null : key), home.sort) };
    };
    const list = library.collections.map((c) => group(c.id, c.name, library.decksIn(c.id)));
    const loose = library.decksIn(null);
    return loose.length > 0 ? [...list, group("none", "No collection", loose)] : list;
  });

  /** What today offers, read with the decks: on each visit, change and focus. */
  let today = $state<Today | null>(null);
  /** The catching-up estimate, read after today's counts (decision 107): it takes longer. */
  let catchingUp = $state<number | null>(null);
  /** Answers that can't be saved yet, while today's offer waits for them. */
  let waiting = $state.raw<Waiting | null>(null);
  let todayReads = 0;
  /** The latest read of today's offer, settled either way. */
  let todayRead: Promise<void> = Promise.resolve();

  $effect(() => {
    void library.changes;
    const read = ++todayReads;
    todayRead = library.core.today(library.day).then(
      (found) => {
        if (read === todayReads) {
          today = found;
          catchingUp = null;
          waiting = null;
          if (found.dueLeftOut) {
            readCatchingUp(read);
          }
        }
      },
      (error: unknown) => {
        // Unknown: the bar says what the decks say, as with no daily time;
        // or, while answers wait to be saved, says that instead.
        if (read === todayReads) {
          today = null;
          catchingUp = null;
          waiting = answersWaiting(error);
        }
      },
    );
  });

  /** The catching-up estimate for today's read `read`, dropped once a later read has begun; unknown, the line stays empty. */
  function readCatchingUp(read: number) {
    library.core.catchingUp(library.day).then(
      (days) => {
        if (read === todayReads) {
          catchingUp = days;
        }
      },
      () => undefined,
    );
  }

  /** Try again: save the answers waiting, then read everything again. */
  async function saveThenRead() {
    await library.core.retryWrites().catch(() => undefined);
    await library.settle();
    // The read the settling started, then the bar it draws.
    await tick();
    await todayRead;
    await tick();
    if (waiting === null) {
      // Try again is gone with the answers it saved: on to what the bar
      // offers now, or the page's title when it offers nothing to press.
      focusIfLost(document.querySelector<HTMLElement>("[data-top] [data-ready] button") ?? pageTitle());
    }
  }

  /** A joining device's cards coming in, while Home has no decks. */
  let joining = $state<string | null>(null);

  let making = $state<Exclude<NewKind, "import"> | null>(null);
  let opener: HTMLElement | null = null;

  function status(decks: readonly DeckSummary[]): string {
    const due = decks.reduce((sum, d) => sum + d.dueCards, 0);
    return due > 0 ? `${due.toLocaleString("en-AU")} due` : decks.length > 0 ? "Nothing due" : "Empty";
  }

  function choose(kind: NewKind, from: HTMLElement) {
    if (kind === "import") {
      router.open("home", "import", {}, from);
      return;
    }
    opener = from;
    making = kind;
  }

  async function make(name: string, collection: string | null) {
    if (making === "deck") {
      try {
        await library.core.createDeck(name, collection);
      } catch (error) {
        // The collection was deleted elsewhere: read again so it leaves the
        // dialog's list, and let the dialog say so.
        if (isGone(error)) {
          await library.settle();
        }
        throw error;
      }
    } else {
      await library.core.createCollection(name);
    }
    // Saved: the dialog closes even if the read after fails, so Create
    // can't be pressed twice for one deck.
    await library.settle();
  }

  function closed() {
    making = null;
    opener?.focus();
  }
</script>

{#snippet newMenu()}
  <NewMenu canImport={library.core.capabilities.files} onchoose={choose} />
{/snippet}

<header class="head">
  <div class="heading">
    <h1 class="title" tabindex="-1">Home</h1>
    {#if library.date !== null}<DateStamp day={calendarDate(library.date)} />{/if}
  </div>
  {#if library.decks.length > 0}{@render newMenu()}{/if}
</header>

{#if library.decks.length === 0}<Joining bind:line={joining} />{/if}

<ReadyBar decks={library.decks} {today} {waiting} onretry={saveThenRead} main={home.main} {joining}>{@render newMenu()}</ReadyBar>
<CatchingUp {today} days={catchingUp} />

{#if library.decks.length > 1}
  <div class="viewbar">
    <SortControl choice={home.sort} onchange={(choice) => (home.sort = choice)} />
    <ViewToggle layout={home.layout} onchange={(layout) => (home.layout = layout)} />
  </div>
{/if}

<div class="sections" class:table={home.layout === "table"}>
  {#each groups as group (group.key)}
    <section data-collection-section aria-labelledby="group-{group.key}">
      <div class="section-head" data-section-head>
        <h2 id="group-{group.key}" dir="auto">{group.name}</h2>
        <span data-section-status>{status(group.decks)}</span>
      </div>
      {#if group.tops.length === 0}
        <p class="empty">Nothing here yet. Add a deck when you're ready.</p>
      {:else if home.layout === "table"}
        <DeckTable
          nodes={group.tops}
          label={group.name}
          sort={home.sort}
          onsort={(choice) => (home.sort = choice)}
          isExpanded={(id) => home.isExpanded(id)}
          ontoggle={(id) => home.toggle(id)}
          onopen={(id, from) => router.push("deck", { id }, from)}
          {now}
        />
      {:else}
        <StackTree
          nodes={group.tops}
          main={home.main}
          {now}
          isExpanded={(id) => home.isExpanded(id)}
          ontoggle={(id) => home.toggle(id)}
          onopen={(id, from) => router.push("deck", { id }, from)}
          reduced={motion.reduced}
          revealed={home.revealed}
        />
      {/if}
    </section>
  {/each}
</div>

{#if making}
  <NameDialog
    title={making === "deck" ? "New deck" : "New collection"}
    action="Create"
    collections={making === "deck" ? library.collections : null}
    collection={library.collections[0]?.id ?? null}
    save={make}
    goneSays="That collection has been deleted, perhaps on another device."
    onclose={closed}
  />
{/if}

<style>
  .head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 1rem;
  }

  .heading {
    display: grid;
    justify-items: start;
    gap: 0.375rem;
    min-width: 0;
  }

  .title {
    margin: 0;
    font-size: 1.75rem;
    font-weight: 700;
    letter-spacing: -0.015em;
    line-height: 1.15;
  }

  :global(.wide) .title {
    font-size: 2.125rem;
  }

  .viewbar {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem 0.75rem;
    margin: 1.5rem 0 -0.375rem;
  }

  .sections {
    display: grid;
    align-items: start;
  }

  /* Stacks: up to three columns, each wide enough for a card at any text
     size. The table needs the width, so its sections run one under another. */
  :global(.wide) .sections:not(.table) {
    grid-template-columns: repeat(auto-fill, minmax(max(min(100%, 15rem), calc((100% - 3.5rem) / 3)), 1fr));
    column-gap: 1.75rem;
  }

  section {
    min-width: 0;
  }

  .section-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.25rem;
    margin: 1.625rem 0 0.75rem;
    padding-bottom: 0.5rem;
    box-shadow: inset 0 -1px 0 var(--rule);
  }

  h2 {
    margin: 0;
    min-width: 0;
    font-size: 1.0625rem;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  .section-head span {
    flex: none;
    color: var(--muted);
    font-size: 0.84375rem;
    white-space: nowrap;
  }

  .empty {
    margin: 0;
    padding: 0.875rem 1rem;
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
