<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Every card: search as you type, filter by state or deck. With nothing
     searched, the collections come first. While drafts or suggested
     changes wait, a Drafts chip shows them in place of the cards. -->
<script lang="ts">
  import { MAX_SEARCH, type BrowseRow, type CardState } from "../core/api";
  import CardList from "../list/CardList.svelte";
  import Drafts from "../list/Drafts.svelte";
  import { listOf } from "../list/pages";
  import Icon from "../nav/Icon.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";
  import Rows, { type Row } from "./Rows.svelte";

  const { router, library, browse } = useApp();

  /** Quiet after typing before searching, so each key isn't a search. */
  const QUIET_MS = 120;
  const CHIPS: readonly [CardState | null, string][] = [
    [null, "All"],
    ["due", "Due"],
    ["learning", "Learning"],
    ["new", "New"],
    ["mastered", "Mastered"],
  ];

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
  // The text searched trails the text typed by the quiet time.
  let searched = $state(browse.text.slice(0, MAX_SEARCH));

  $effect(() => {
    const text = browse.text.slice(0, MAX_SEARCH);
    if (text === searched) {
      return;
    }
    const timer = setTimeout(() => (searched = text), QUIET_MS);
    return () => clearTimeout(timer);
  });

  // Each new query is a new list; answers to an older one are never shown.
  const source = $derived(listOf(library.core, { text: searched, state: browse.state, deck: browse.deck }));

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

  const searching = $derived(browse.text.trim() !== "" || browse.state !== null || browse.deck !== null);
  // The note describes the list shown, so it follows the search, not the typing.
  const filtered = $derived(browse.state !== null || browse.deck !== null);
  /** A row's deck by name; an archived one (or one inside it) says so, as Home doesn't show it. */
  const deckName = (id: string) => {
    const deck = library.deck(id);
    return deck === undefined ? "" : deck.hidden ? `${deck.name} (archived)` : deck.name;
  };
  const filterDeck = $derived(browse.deck === null ? null : (library.deck(browse.deck)?.name ?? "Deleted deck"));

  /** `none` stands for the decks in no collection. */
  const rows: Row[] = $derived([
    ...library.collections.map((c) => ({ key: c.id, label: c.name, decks: library.decksIn(c.id).length })),
    ...(library.decksIn(null).length > 0 ? [{ key: "none", label: "No collection", decks: library.decksIn(null).length }] : []),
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
<label class="search">
  <Icon name="search" />
  <input type="search" placeholder="Search cards" aria-label="Search cards" maxlength={MAX_SEARCH} bind:value={browse.text} bind:this={field} oninput={() => (browse.drafts = false)} />
</label>
<div class="chips">
  <fieldset>
    <legend class="hidden">Show</legend>
    {#each CHIPS as [state, label] (label)}
      <label class="chip"><input type="radio" name="browse-state" checked={browse.state === state && !showingDrafts} onchange={() => ((browse.state = state), (browse.drafts = false))} />{label}</label>
    {/each}
  </fieldset>
  {#if waiting > 0}
    <button class="chip waiting" aria-pressed={showingDrafts} data-drafts-chip onclick={() => (browse.drafts = !showingDrafts)}>Drafts <b>{waiting.toLocaleString("en-AU")}</b></button>
  {/if}
  {#if browse.deck !== null}
    <span class="chip deck" data-deck-chip>
      <span dir="auto">{filterDeck}</span>
      <button aria-label="Stop filtering by {filterDeck}" onclick={() => (browse.deck = null)}><Icon name="close" /></button>
    </span>
  {/if}
</div>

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
    <p class="note" data-no-matches>{searched.trim() !== "" ? "No cards match. Try fewer words." : filtered ? "No cards match. Try another filter." : "No cards yet. Cards you add will show here."}</p>
  {/if}
  <CardList {source} changes={library.changes} label="Cards" {deckName} onopen={openCard} bind:count bind:failed />
{/if}

<style>
  .search {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.625rem;
    margin-bottom: 0.75rem;
    padding: 0 0.875rem;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--muted);
  }

  /* The pill shows the field's focus, as the base style shows every control's. */
  .search:focus-within {
    outline: 2px solid var(--ink);
    outline-offset: 2px;
  }

  input[type="search"] {
    flex: 1;
    min-width: 0;
    min-height: 2.625rem;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 1rem;
  }

  input[type="search"]:focus-visible {
    outline: none;
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    margin-bottom: 1.5rem;
  }

  fieldset {
    display: contents;
  }

  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .chip {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.25rem;
    padding: 0 0.75rem;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: inset 0 0 0 1px var(--line);
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }

  /* The radio lies unseen over its whole chip, so the chip is its target. */
  .chip input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }

  .chip:has(input:checked) {
    background: var(--ink);
    box-shadow: none;
    color: var(--surface);
  }

  /* Waiting to be kept: the chip's edge is dashed, as each draft's is. */
  .waiting {
    border: 0;
    box-shadow: none;
    outline: 1.5px dashed var(--line);
    outline-offset: -1.5px;
    color: var(--ink);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 600;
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

  .chip:has(input:focus-visible) {
    outline: 2px solid var(--ink);
    outline-offset: 2px;
  }

  .deck {
    max-width: 100%;
    padding-inline-end: 0.25rem;
    background: var(--sunk);
    cursor: default;
  }

  .deck span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .deck button {
    display: grid;
    place-items: center;
    flex: none;
    width: 2rem;
    height: 2rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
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
