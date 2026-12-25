<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Every card: search as you type, filter and sort. With nothing
     searched or filtered, the collections come first. While drafts or suggested
     changes wait, a Drafts chip shows them in place of the cards. -->
<script lang="ts">
  import type { BrowseRow } from "../core/api";
  import { buildTree } from "../home/tree";
  import { askedSort } from "../list/card-sort";
  import CardList from "../list/CardList.svelte";
  import Drafts from "../list/Drafts.svelte";
  import { asked, chosen } from "../list/filter";
  import { filterDecks } from "../list/filter-decks";
  import ListTools from "../list/ListTools.svelte";
  import { listOf } from "../list/pages";
  import { searchedText } from "../list/searched.svelte";
  import SearchField from "../list/SearchField.svelte";
  import { useApp } from "../nav/context";
  import { NO_COLLECTION } from "../nav/page-names";
  import PageHead from "./PageHead.svelte";
  import Rows, { type Row } from "./Rows.svelte";

  const { router, library, browse, cardLists } = useApp();

  let field = $state<HTMLInputElement>();
  /** Drafts and suggested changes waiting, read again with each change. */
  let waiting = $state(0);
  let countReads = 0;

  $effect(() => {
    void library.changes;
    const read = ++countReads;
    library.core.draftCounts().then(
      (counts) => {
        if (read === countReads) waiting = counts.drafts + counts.suggestions;
      },
      () => undefined,
    );
  });

  const showingDrafts = $derived(browse.drafts && waiting > 0);
  let count = $state<number | null>(null);
  let failed = $state(false);
  /** The last count answered, kept while the next search is on its way. */
  let shown = $state<number | null>(null);
  const searched = searchedText(() => browse.text);

  // Each new query is a new list; answers to an older one are never shown.
  const source = $derived(listOf(library.core, { text: searched.text, deck: null, ...asked(browse.filter), sort: askedSort(cardLists.sort) }));

  $effect(() => {
    if (count !== null) {
      shown = count;
    }
  });

  // Cmd+K or the sidebar's field asked for the search field.
  $effect(() => {
    if (field && browse.focusAsked > browse.focusDone) {
      browse.focusDone = browse.focusAsked;
      field.focus();
    }
  });

  const filtered = $derived(chosen(browse.filter).length > 0);
  const searching = $derived(browse.text.trim() !== "" || filtered);
  /** The decks to filter by: archived ones too, as their cards are listed here. */
  const decks = $derived(filterDecks(buildTree([...library.decks, ...library.hiddenDecks], "")));
  /** A row's deck by name; an archived one (or one inside it) says so, as Home doesn't show it. */
  const deckName = (id: string) => {
    const deck = library.deck(id);
    return deck === undefined ? "" : deck.hidden ? `${deck.name} (archived)` : deck.name;
  };

  /** `none` stands for the decks in no collection. */
  const rows: Row[] = $derived([
    ...library.collections.map((c) => ({ key: c.id, label: c.name, decks: library.decksIn(c.id).length })),
    ...(library.decksIn(null).length > 0 ? [{ key: "none", label: NO_COLLECTION, decks: library.decksIn(null).length }] : []),
  ].map(({ key, label, decks }) => ({
    key,
    label,
    detail: decks === 1 ? "1 deck" : `${decks} decks`,
    open: (from: HTMLElement) => router.push("collection", { id: key }, from),
  })));

  function cards(n: number): string {
    return n === 1 ? "1 card" : `${n.toLocaleString("en-AU")} cards`;
  }

  function openCard(row: BrowseRow, from: HTMLElement) {
    router.push("card", { id: row.id }, from);
  }
</script>

<PageHead title="Browse" />
<div class="search">
  <SearchField label="Search cards" bind:text={browse.text} bind:field oninput={() => (browse.drafts = false)} />
</div>
{#if waiting > 0}
  <button class="waiting" aria-pressed={showingDrafts} data-drafts-chip onclick={() => (browse.drafts = !showingDrafts)}>Drafts <b>{waiting.toLocaleString("en-AU")}</b></button>
{/if}
{#if !showingDrafts}
  <div class="tools">
    <ListTools filter={browse.filter} onfilter={(filter) => (browse.filter = filter)} {decks} spansDecks deck={null} />
  </div>
{/if}

{#if showingDrafts}
  <Drafts onempty={() => (browse.drafts = false)} />
{:else}
  {#if !searching}
    <h2 class="section">Collections</h2>
    <Rows {rows} kind="collection" />
  {/if}

  <h2 class="section count" data-count-heading aria-live="polite">{shown === null ? "Cards" : cards(shown)}</h2>
  {#if failed}
    <p class="note" data-search-failed role="alert">Kata couldn't search. Try again.</p>
  {:else if count === 0}
    <p class="note" data-no-matches>{searched.text.trim() !== "" ? (filtered ? "No cards match. Try fewer words, or clear the filter." : "No cards match. Try fewer words.") : filtered ? "No cards match. Try another filter." : "No cards yet. Cards you add will show here."}</p>
  {/if}
  <CardList {source} changes={library.changes} label="Cards" {deckName} archived={(id) => library.deck(id)?.hidden ?? false} columns={cardLists.columns} order={cardLists.sort} onorder={(order) => (cardLists.sort = order)} onopen={openCard} bind:count bind:failed />
{/if}

<style>
  .search {
    display: flex;
    margin-bottom: 0.75rem;
  }

  .tools {
    margin-bottom: 1.5rem;
  }

  /* Waiting to be kept: the chip's edge is dashed, as each draft's is. */
  .waiting {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.25rem;
    margin-bottom: 0.75rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    outline: 1.5px dashed var(--line);
    outline-offset: -1.5px;
    color: var(--ink);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }

  .waiting[aria-pressed="true"] {
    outline: 0;
    background: var(--ink);
    color: var(--surface);
  }

  .waiting:focus-visible {
    outline: 2px solid var(--ink);
    outline-offset: 2px;
  }

  .count {
    margin-top: 1.5rem;
  }

  .note {
    margin: 0 0 0.75rem;
    color: var(--muted);
    font-size: 0.9375rem;
  }
</style>
