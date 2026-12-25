<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Above a list of cards: what it is filtered by, how it is sorted and
     which columns it shows. What is filtered stays in view below, each with
     a cross. -->
<script lang="ts">
  import { useApp } from "../nav/context";
  import Icon from "../nav/Icon.svelte";
  import Popover from "../nav/Popover.svelte";
  import SortBar from "../nav/SortBar.svelte";
  import { CARD_COLUMNS, COLUMN_NAMES } from "./card-columns";
  import { CARD_ORDERS, risingNow, shownSort, turned, type OrderKey } from "./card-sort";
  import { chosen, cleared, NO_FILTER, summary, type CardFilter } from "./filter";
  import type { FilterDeck } from "./filter-decks";
  import FilterMenu from "./FilterMenu.svelte";
  import Ticks from "./Ticks.svelte";

  interface Props {
    filter: CardFilter;
    onfilter: (filter: CardFilter) => void;
    /** The decks the filter offers; none where the list holds one deck's cards. */
    decks: readonly FilterDeck[];
    /** Whether the list holds more than one deck's cards. */
    spansDecks: boolean;
    /** The deck listed, or `null` for every card. */
    deck: string | null;
  }

  const { filter, onfilter, decks, spansDecks, deck }: Props = $props();
  const { library, cardLists } = useApp();

  const HEADS: readonly (readonly [string, readonly OrderKey[]])[] = [
    ["Decks", ["order"]],
    ["Dates", ["due", "studied", "added"]],
    ["Progress", ["known"]],
    ["Text", ["question"]],
  ];
  const groups = $derived(
    HEADS.filter(([head]) => spansDecks || head !== "Decks").map(([head, keys]) => ({ head, keys: keys.map((key) => ({ key, label: CARD_ORDERS[key].label, icon: CARD_ORDERS[key].icon })) })),
  );
  const sort = $derived(shownSort(cardLists.sort, spansDecks));
  const way = $derived.by(() => {
    const ways = CARD_ORDERS[sort.key].ways;
    if (ways === null) return null;
    const [usual, other] = ways;
    return sort.way === "usual" ? { now: usual, other, rising: risingNow(sort) } : { now: other, other: usual, rising: risingNow(sort) };
  });
  const set = $derived(chosen(filter));
  const deckName = (id: string) => decks.find((d) => d.id === id)?.name ?? library.deck(id)?.name;
  const columnLines = CARD_COLUMNS.map((c) => ({ id: c, name: COLUMN_NAMES[c] }));

  let clear = $state<HTMLButtonElement>();
  let bar: HTMLElement;

  /** Take one filter away; focus goes to what is left, never to the page. */
  function without(kind: (typeof set)[number]) {
    const next = cleared(filter, kind);
    onfilter(next);
    (chosen(next).length > 0 ? clear : bar.querySelector<HTMLElement>("[data-popover=filter]"))?.focus();
  }

  function clearAll() {
    onfilter(NO_FILTER);
    bar.querySelector<HTMLElement>("[data-popover=filter]")?.focus();
  }
</script>

<div class="bar" bind:this={bar} data-list-tools>
  <FilterMenu {filter} {onfilter} {decks} {deckName} readTags={() => library.core.tagsUsed(deck)} changes={library.changes} />
  <SortBar label="Sort cards" {groups} chosen={sort.key} {way} onkey={(key) => (cardLists.sort = { key, way: "usual" })} onturn={() => (cardLists.sort = turned(sort))} />
  <span class="columns">
    <Popover label="Columns" icon="columns" word="Columns" name="columns">
      <Ticks lines={columnLines} find="Find" isOn={(c) => cardLists.columns.some((on) => on === c)} ontick={(c, on) => (cardLists.columns = CARD_COLUMNS.filter((k) => (k === c ? on : cardLists.columns.includes(k))))} />
    </Popover>
  </span>
</div>
{#if set.length > 0}
  <div class="set" role="group" aria-label="Filtered by" data-filtered>
    {#each set as kind (kind)}
      {@const words = summary(kind, filter, deckName)}
      <button class="chip" data-filter-chip={kind} aria-label="{words}. Remove this filter" onclick={() => without(kind)}><span class="words" dir="auto">{words}</span><Icon name="close" /></button>
    {/each}
    <button class="clear" data-clear-filters aria-label="Clear every filter" bind:this={clear} onclick={clearAll}>Clear</button>
  </div>
{/if}

<style>
  .bar,
  .set {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
  }

  :global(.app:not(.wide)) .bar {
    gap: 0.375rem;
  }

  /* A phone shows only the column it is sorted by. */
  :global(.app:not(.wide)) .columns {
    display: none;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 0.4375rem;
    min-width: 0;
    max-width: 100%;
    min-height: 2rem;
    padding: 0 0.625rem 0 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--select);
    box-shadow: inset 0 0 0 1px var(--rule);
    color: var(--ink);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 500;
    cursor: pointer;
  }

  .chip :global(.icon) {
    width: 0.875rem;
    height: 0.875rem;
  }

  .chip:hover :global(.icon) {
    stroke-width: 2.4;
  }

  .words {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .clear {
    min-height: 2rem;
    padding: 0 0.375rem;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }
</style>
