<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The desktop sidebar: search, the places, Add card, and the collections with their decks. -->
<script lang="ts">
  import { MAX_SEARCH } from "../core/api";
  import { buildTree } from "../home/tree";
  import { useApp } from "./context";
  import Icon, { type IconName } from "./Icon.svelte";
  import { NO_COLLECTION } from "./page-names";
  import type { Place } from "./router.svelte";

  const PLACES: readonly [Place, string, IconName][] = [
    ["home", "Home", "home"],
    ["browse", "Browse", "search"],
    ["stats", "Stats", "stats"],
  ];

  const { router, library, browse } = useApp();

  /**
   * Clicking or typing in the field opens Browse, which takes the focus and
   * what was typed. Tabbing onto it does not, so Tab carries on through the
   * sidebar.
   */
  function search() {
    browse.askFocus();
    router.go("browse");
  }

  /** Each top deck's cards due, everything inside it counted (decision 112). */
  const dueUnder = $derived(new Map(buildTree(library.decks, "").map((node) => [node.deck.id, node.totals.dueCards])));
  const groups = $derived([
    ...library.collections.map((c) => ({ key: c.id, name: c.name, decks: library.decksIn(c.id).filter((d) => d.parent === null) })),
    { key: "none", name: NO_COLLECTION, decks: library.decksIn(null).filter((d) => d.parent === null) },
  ].filter((g) => g.decks.length > 0));

  const openDeck = $derived(router.current.page === "deck" ? router.current.params["id"] : undefined);

  /** New cards go in the deck on screen, else the first in the deck list (the core's order, as Home shows it). */
  function addCard(from: HTMLElement) {
    const here = router.current.page === "deck" || router.current.page === "editor" ? (router.current.params["id"] ?? router.current.params["deck"]) : undefined;
    const into = here !== undefined && library.deck(here) ? here : library.decks[0]?.id;
    if (into !== undefined) {
      router.push("editor", { deck: into }, from);
    }
  }

  function deck(id: string, from: HTMLElement) {
    router.open("home", "deck", { id }, from);
  }
</script>

<aside class="side" data-sidebar aria-label="Library">
  <div class="list" data-sidebar-list>
  <label class="search">
    <Icon name="search" />
    <input
      type="search"
      placeholder="Search cards"
      aria-label="Search cards"
      maxlength={MAX_SEARCH}
      bind:value={browse.text}
      onclick={search}
      oninput={search}
    />
  </label>
  <nav aria-label="Places">
    {#each PLACES as [place, label, icon] (place)}
      <button
        class="item"
        class:on={router.place === place && router.depth === 0}
        data-place={place}
        aria-current={router.place === place ? "page" : undefined}
        onclick={() => router.go(place)}><Icon name={icon} />{label}</button
      >
    {/each}
  </nav>
  {#if library.decks.length > 0}
    <button class="item" data-add-card onclick={(e) => addCard(e.currentTarget)}><Icon name="plus" />Add card</button>
  {/if}
  <h2 class="head">Collections</h2>
  {#each groups as group (group.key)}
    <p class="collection" class:loose={group.key === "none"} data-sidebar-collection>{#if group.key !== "none"}<Icon name="folder" />{/if}<span class="name">{group.name}</span></p>
    {#each group.decks as d (d.id)}
      <button class="deck" class:on={openDeck === d.id} data-sidebar-deck={d.id} onclick={(e) => deck(d.id, e.currentTarget)}>
        <span class="name" title={d.name}>{d.name}</span>
        {#if (dueUnder.get(d.id) ?? 0) > 0}<span class="due">{(dueUnder.get(d.id) ?? 0).toLocaleString("en-AU")}</span>{/if}
      </button>
    {/each}
  {/each}
  </div>
  <div class="foot">
    <button
      class="item"
      class:on={router.place === "settings"}
      data-place="settings"
      aria-current={router.place === "settings" ? "page" : undefined}
      onclick={() => router.go("settings")}><Icon name="settings" />Settings</button
    >
  </div>
</aside>

<style>
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--sidebar);
    box-shadow: inset -1px 0 0 var(--rule);
    font-size: 0.90625rem;
  }

  /* A long library scrolls above Settings; nothing in it is squeezed to fit. */
  .list {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    padding: 1rem 0.75rem 0.5rem;
    overflow-y: auto;
    /* Room for the focus ring of a deck reached by keyboard. */
    scroll-padding-block: 0.5rem;
    scrollbar-width: none;
  }

  .list > * {
    flex-shrink: 0;
  }

  .search {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.375rem;
    margin-bottom: 0.875rem;
    padding: 0 0.75rem;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--muted);
  }

  /* The pill shows the field's focus, as the base style shows every control's. */
  .search:focus-within {
    outline: 2px solid var(--ink);
    outline-offset: 2px;
  }

  input {
    flex: 1;
    min-width: 0;
    min-height: 2.375rem;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
  }

  input:focus-visible {
    outline: none;
  }

  nav {
    display: grid;
  }

  button {
    border: 0;
    background: none;
    text-align: start;
    cursor: pointer;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    width: 100%;
    min-height: 2.25rem;
    padding: 0.25rem 0.75rem;
    border-radius: 999px;
  }

  .on {
    background: var(--select);
    box-shadow: inset 0 0 0 1px var(--rule);
    font-weight: 600;
  }

  .head {
    margin: 1.25rem 0.25rem 0.25rem 0.75rem;
    color: var(--muted);
    font-size: 0.78125rem;
    font-weight: 600;
  }

  .collection {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    margin: 0.625rem 0.75rem 0.125rem;
    font-weight: 600;
  }

  .collection :global(.icon) {
    color: var(--muted);
  }

  /* In line with the names that follow a folder. */
  .loose {
    padding-left: 1.875rem;
    color: var(--muted);
    font-weight: 400;
  }

  .deck {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    width: 100%;
    min-height: 2rem;
    padding: 0.25rem 0.75rem 0.25rem 2.625rem;
    border-radius: 999px;
  }

  /* A name synced from elsewhere can be very long: show the start of it.
     The whole name is still the button's accessible name. */
  .name {
    overflow-wrap: anywhere;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
  }

  .due {
    color: var(--muted);
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
  }

  /* Always in reach, however long the list above it. */
  .foot {
    display: grid;
    flex: none;
    padding: 0.5rem 0.75rem 0.75rem;
    box-shadow: inset 0 1px 0 var(--rule);
  }
</style>
