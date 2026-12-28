<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Home: what's ready, and every deck as a stack, by collection, sorted as chosen on this device. -->
<script lang="ts">
  import { tick } from "svelte";
  import { answersWaiting, isGone, type DeckSummary, type Today, type Waiting } from "../core/api";
  import CatchingUp from "../home/CatchingUp.svelte";
  import CollectionHead from "../home/CollectionHead.svelte";
  import Joining from "../home/Joining.svelte";
  import { dayText } from "../home/card";
  import ChosenBar from "../home/ChosenBar.svelte";
  import { Choosing } from "../home/choosing.svelte";
  import NewMenu, { type NewKind } from "../home/NewMenu.svelte";
  import ReadyBar from "../home/ReadyBar.svelte";
  import SortControl from "../home/SortControl.svelte";
  import DeckTable from "../home/DeckTable.svelte";
  import StackTree from "../home/StackTree.svelte";
  import { buildTree, sortTree, type TreeNode } from "../home/tree";
  import ViewToggle from "../home/ViewToggle.svelte";
  import NameDialog from "../names/NameDialog.svelte";
  import { pageIfAny, useApp } from "../nav/context";
  import { NO_COLLECTION } from "../nav/page-names";
  import { focusIfLost, pageTitle } from "../nav/stray-focus";

  interface Group {
    readonly key: string;
    readonly name: string;
    readonly decks: readonly DeckSummary[];
    /** Its top decks, each with what is inside it, in the chosen order. */
    readonly tops: readonly TreeNode[];
  }

  const { router, library, home, motion } = useApp();
  const page = pageIfAny();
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
    return loose.length > 0 ? [...list, group("none", NO_COLLECTION, loose)] : list;
  });

  /** Decks being chosen, to move, archive or delete together (decision 194). */
  const choosing = new Choosing(() => tree);
  const choosers = $derived(choosing.on ? choosing : null);
  let selectButton = $state<HTMLButtonElement>();

  $effect(() => {
    home.choosing = choosing.on;
    return () => (home.choosing = false);
  });

  // The last deck gone, there is nothing left to choose.
  $effect(() => {
    if (choosing.on && library.decks.length === 0) stopChoosing();
  });

  function stopChoosing() {
    choosing.stop();
    // The same button is Select again; with no decks it's gone, and the title is next.
    void tick().then(() => (selectButton ?? pageTitle())?.focus({ preventScroll: true }));
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.defaultPrevented || !choosing.on || page?.top === false || document.querySelector("dialog[open]")) return;
    event.preventDefault();
    stopChoosing();
  }

  /** Whether the table has a learn-by date to show; a top deck's is the soonest of any inside it. */
  const dated = $derived(tree.some((node) => node.totals.learnBy !== null));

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
    if (decks.length === 0) return "Empty";
    const held = decks.length === 1 ? "1 deck" : `${decks.length.toLocaleString("en-AU")} decks`;
    return `${held}, ${due > 0 ? `${due.toLocaleString("en-AU")} due` : "nothing due"}`;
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
        if (home.isFolded(collection ?? "none")) home.fold(collection ?? "none");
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

<svelte:window {onkeydown} />

{#snippet newMenu()}
  <NewMenu canImport={library.core.capabilities.files} onchoose={choose} />
{/snippet}

<header class="head">
  <h1 class="title" tabindex="-1">Home</h1>
  {#if library.decks.length > 0}{@render newMenu()}{/if}
</header>

{#if library.decks.length === 0}<Joining bind:line={joining} />{/if}

<ReadyBar decks={library.decks} {today} {waiting} onretry={saveThenRead} main={home.main} {joining}>{@render newMenu()}</ReadyBar>
<CatchingUp {today} days={catchingUp} />

{#if groups.length > 0}
  <div class="viewbar" class:choosing={choosing.on}>
    <h2 id="decks">{library.collections.length > 0 ? "Collections" : "Decks"}</h2>
    {#if choosing.on || library.decks.length > 1}
      <button class="select" class:done={choosing.on} bind:this={selectButton} data-select onclick={() => (choosing.on ? stopChoosing() : choosing.start())}>{choosing.on ? "Done" : "Select"}</button>
    {/if}
    {#if library.decks.length > 1 && !choosing.on}
      <SortControl choice={home.sort} onchange={(choice) => (home.sort = choice)} />
      <ViewToggle layout={home.layout} onchange={(layout) => (home.layout = layout)} />
    {/if}
  </div>
{/if}

<div class="sections" class:table={home.layout === "table"}>
  {#each groups as group (group.key)}
    {@const headed = library.collections.length > 0}
    {@const folded = headed && home.isFolded(group.key)}
    <section data-collection-section class:plain={!headed} aria-labelledby={headed ? `group-${group.key}` : "decks"}>
      {#if headed}
        <CollectionHead
          id="group-{group.key}"
          name={group.name}
          status={status(group.decks)}
          folder={group.key !== "none"}
          {folded}
          onfold={() => home.fold(group.key)}
          onopen={(from) => router.push("collection", { id: group.key }, from)}
          chosen={choosers !== null && group.tops.length > 0 ? choosers.among(group.tops) : null}
          onchoose={(on) => choosing.choose(group.tops.map((node) => node.deck.id), on)}
        />
      {/if}
      {#if folded}
        <!-- Folded away: its heading still says what it holds. -->
      {:else if group.tops.length === 0}
        <p class="empty">Nothing here yet. Add a deck when you're ready.</p>
      {:else if home.layout === "table"}
        <DeckTable
          nodes={group.tops}
          label={headed ? group.name : "Decks"}
          sort={home.sort}
          onsort={(choice) => (home.sort = choice)}
          isExpanded={(id) => home.isExpanded(id)}
          ontoggle={(id) => home.toggle(id)}
          onopen={(id, from) => router.push("deck", { id }, from)}
          {dated}
          {now}
          choosing={choosers}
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
          choosing={choosers}
        />
      {/if}
    </section>
  {/each}
</div>

{#if choosing.on}<ChosenBar {choosing} />{/if}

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
    align-items: center;
    gap: 1rem;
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
    margin-top: var(--space-part);
  }

  /* Over its collections' names, so larger than they are. On a phone it has
     its own line; the bar under it fills the next. */
  h2 {
    flex: 1 0 100%;
    margin: 0;
    font-size: 1.375rem;
    font-weight: 700;
    letter-spacing: -0.01em;
    line-height: 1.3;
  }

  :global(.wide) h2 {
    flex: 1 0 auto;
  }

  /* On a phone it stands on the heading's line, and the sort bar under it. */
  :global(.app:not(.wide)) h2 {
    flex: 1 0 calc(100% - 6rem);
  }

  /* As the sort bar beside it is; a taller target than it looks. */
  .select {
    position: relative;
    flex: none;
    min-height: 2.125rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    font-weight: 500;
    font-size: 0.8125rem;
    cursor: pointer;
  }

  .select::after {
    content: "";
    position: absolute;
    inset: -0.3125rem 0;
  }

  .select.done {
    background: var(--action);
    color: var(--action-ink);
    font-weight: 600;
  }

  /* Done stays in reach however far down the decks go: at the screen's edge,
     past the room the page keeps above, and as wide as the page, so no pile
     shows beside it. */
  .viewbar.choosing {
    position: sticky;
    top: -1.25rem;
    z-index: 3;
    margin-inline: -1.125rem;
    padding: 0.5rem 1.125rem;
    background: var(--bg);
  }

  :global(.wide) .viewbar.choosing {
    top: -2.125rem;
    margin-inline: -2.75rem;
    padding-inline: 2.75rem;
  }

  .plain {
    margin-top: var(--space-head);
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

  .empty {
    margin: 0;
    padding: var(--space-pad);
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
