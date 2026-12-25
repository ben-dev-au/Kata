<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A long list of cards, drawn only near the screen. Rows are one fixed
     height, so where each sits needs no measuring; their pages come from
     `PageCache`. The page around it scrolls. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { BrowseRow } from "../core/api";
  import Icon from "../nav/Icon.svelte";
  import { agoWords } from "../home/ago";
  import { cardColumns, COLUMN_NAMES, COLUMN_REM, type CardColumn } from "./card-columns";
  import { CARD_ORDERS, DECK_ORDER, risingNow, shownSort, turned, type CardOrder, type OrderKey } from "./card-sort";
  import { dueWords, knownWords } from "./card-words";
  import { kindOf } from "../editor/draft";
  import { PageCache, type PageSource } from "./pages";
  import StateMark from "./StateMark.svelte";
  import { STATE_NAMES } from "./states";

  interface Props {
    /** Pages of rows; a new source starts the list again. */
    source: PageSource;
    /** The library's change count: a change reads the rows on screen again. */
    changes: number;
    /** The list's name, for screen readers. */
    label: string;
    /** A deck's name for each row, when the list spans decks. */
    deckName?: ((id: string) => string) | null;
    /** Whether a deck is archived, so its cards aren't asked. */
    archived?: (deck: string) => boolean;
    /** The columns chosen, shown where there is room. */
    columns?: readonly CardColumn[];
    /** How the list is sorted, and what a column's head asks for instead. */
    order?: CardOrder;
    onorder?: (order: CardOrder) => void;
    onopen: (row: BrowseRow, from: HTMLElement) => void;
    /** How many rows match: `null` until the first page answers. */
    count?: number | null;
    /** Whether the last read failed. */
    failed?: boolean;
  }

  let { source, changes, label, deckName = null, archived = () => false, columns = [], order = DECK_ORDER, onorder, onopen, count = $bindable(null), failed = $bindable(false) }: Props = $props();

  const ROW_REM = 3.25;
  /** Rows drawn beyond each edge of the screen. */
  const EXTRA = 8;

  /** Days a prompt's gap reaches when it is mastered: a full bar. */
  const MASTERED_DAYS = 21;

  let list: HTMLElement;
  /** The list's width and ten rem, in px, kept up to date as the window or the text size changes. */
  let width = $state(0);
  let tenRem = $state(0);
  const cells = $derived(width > 0 && tenRem > 0 ? cardColumns({ chosen: columns, key: order.key, width: (10 * width) / tenRem }) : []);
  /** Each part of a row and its head: the mark, the question, then the columns. */
  const parts = $derived(["1.5rem", "minmax(0, 1fr)", ...cells.map((c) => `${String(COLUMN_REM[c])}rem`)].join(" "));
  const sorted = $derived(shownSort(order, deckName !== null));
  let version = $state(0);
  let rowPx = $state(52);
  let firstSeen = $state(0);
  let seen = $state(20);
  const cache = $derived(new PageCache(source, () => (version += 1)));
  const total = $derived.by(() => {
    void version;
    return cache.total ?? 0;
  });
  /** Whether there are rows to head. While a new source answers, as the last one had: a head just pressed stays, and the keyboard's place with it. */
  let hadRows = false;
  const headed = $derived.by(() => {
    void version;
    if (cache.total !== null) hadRows = cache.total > 0;
    return hadRows;
  });
  const from = $derived(Math.max(0, firstSeen - EXTRA));
  const to = $derived(Math.min(total, firstSeen + seen + EXTRA));
  const rows = $derived.by(() => {
    void version;
    return Array.from({ length: Math.max(0, to - from) }, (_, k) => ({ index: from + k, row: cache.row(from + k) }));
  });

  /** Reads started; only the latest one's outcome shows as `failed`. */
  let reads = 0;
  /** Whether the latest read is still to answer. */
  let reading = $state(false);
  const read = (pending: Promise<void>) => {
    const latest = ++reads;
    reading = true;
    const settle = (outcome: boolean) => {
      if (latest === reads) {
        failed = outcome;
        reading = false;
      }
    };
    return pending.then(
      () => {
        settle(false);
      },
      () => {
        settle(true);
      },
    );
  };
  /**
   * Whether the first page is still to come, for screen readers: while a
   * read for it is on its way, or before any has failed.
   */
  const loading = $derived.by(() => {
    void version;
    return cache.total === null && (reading || !failed);
  });

  $effect(() => {
    void read(cache.view(from, to));
  });

  $effect(() => {
    void version;
    count = cache.total;
  });

  // Each change after the first draw reads the rows on screen again.
  let lastChanges = untrack(() => changes);
  $effect(() => {
    if (changes !== lastChanges) {
      lastChanges = changes;
      void untrack(() => read(cache.refresh(from, to)));
    }
  });

  /** Now, read again with each change: "Today" and "Yesterday" count from its day. */
  const now = $derived.by(() => {
    void changes;
    return Date.now();
  });

  function words(row: BrowseRow, column: CardColumn): string {
    switch (column) {
      case "due":
        return dueWords(row, now, archived(row.deck));
      case "studied":
        return agoWords(row.studied, now);
      case "added":
        return agoWords(row.added, now);
      case "known":
        return knownWords(row.known);
      case "kind":
        return kindOf(row.kind).name;
    }
  }

  /** What goes under a question: its deck, and that it is suspended where no column says so. */
  function detail(row: BrowseRow): string {
    return [deckName?.(row.deck) ?? "", row.suspended && !cells.includes("due") ? "Suspended" : ""].filter((part) => part !== "").join(", ");
  }

  onMount(() => {
    const scroller = list.closest<HTMLElement>("[data-page]") ?? document.documentElement;
    const measure = () => {
      rowPx = parseFloat(getComputedStyle(document.documentElement).fontSize) * ROW_REM;
    };
    const place = () => {
      const offset = scroller.getBoundingClientRect().top - list.getBoundingClientRect().top;
      firstSeen = Math.max(0, Math.floor(offset / rowPx));
      seen = Math.ceil(scroller.clientHeight / rowPx) + 1;
    };
    const resized = new ResizeObserver(() => {
      measure();
      place();
    });
    measure();
    place();
    resized.observe(scroller);
    scroller.addEventListener("scroll", place, { passive: true });
    return () => {
      // A read still to answer says nothing of the list that takes this one's place.
      reads += 1;
      resized.disconnect();
      scroller.removeEventListener("scroll", place);
    };
  });
</script>

{#snippet head(key: OrderKey, text: string)}
  {@const on = sorted.key === key}
  {@const ways = CARD_ORDERS[key].ways}
  <button
    class="colsort"
    class:on
    data-card-column={key}
    aria-label={on && ways ? `${text}: ${ways[sorted.way === "usual" ? 0 : 1].toLowerCase()}. Switch to ${ways[sorted.way === "usual" ? 1 : 0].toLowerCase()}` : `${text}. Sort by ${CARD_ORDERS[key].label.toLowerCase()}`}
    onclick={() => onorder?.(on ? turned(sorted) : { key, way: "usual" })}>{text}{#if on}<Icon name={risingNow(sorted) ? "up" : "down"} />{/if}</button
  >
{/snippet}

<span class="rem" aria-hidden="true" bind:clientWidth={tenRem}></span>
{#if cells.length > 0 && headed}
  <div class="heads" role="group" aria-label="Columns" data-card-heads style:--parts={parts}>
    <span class="first">{@render head("question", "Card")}</span>
    {#each cells as column (column)}
      <span>{#if column === "kind"}<span class="colsort still">{COLUMN_NAMES[column]}</span>{:else}{@render head(column, COLUMN_NAMES[column])}{/if}</span>
    {/each}
  </div>
{/if}
<div class="list" bind:clientWidth={width} style:--parts={parts} role="list" aria-label={label} data-card-list bind:this={list} style:height="{total * rowPx}px" aria-busy={loading}>
  {#each rows as { index, row } (index)}
    <div class="slot" role="listitem" aria-setsize={total} aria-posinset={index + 1} data-row style:transform="translateY({index * rowPx}px)" style:height="{rowPx}px">
      {#if row}
        {@const under = detail(row)}
        <button class="row" data-card={row.id} data-state={row.state} data-suspended={row.suspended || undefined} onclick={(e) => onopen(row, e.currentTarget)}>
          <StateMark state={row.suspended ? "suspended" : row.state} />
          <span class="text">
            <span class="front" data-front dir="auto">{row.front || "(empty front)"}</span>
            <span class="sr">{row.suspended ? "Suspended" : STATE_NAMES[row.state]}. </span>
            {#if under !== ""}<span class="detail" data-row-detail><span data-row-deck dir="auto">{under}</span></span>{/if}
          </span>
          {#each cells as column (column)}
            <span class="cell" class:sorted={column === sorted.key} data-cell={column}>
              <span class="sr">{COLUMN_NAMES[column]}: </span>
              {#if column === "known" && row.known !== null}<span class="known" class:full={row.known >= MASTERED_DAYS} aria-hidden="true"><i style:width="{Math.min(100, (100 * row.known) / MASTERED_DAYS)}%"></i></span>{/if}
              {words(row, column)}
            </span>
          {/each}
        </button>
      {/if}
    </div>
  {/each}
</div>

<style>
  .list {
    position: relative;
    contain: layout;
    width: 100%;
  }

  .slot {
    position: absolute;
    inset: 0 0 auto;
    padding-bottom: 0.25rem;
  }

  .rem {
    position: fixed;
    width: 10rem;
    height: 0;
    visibility: hidden;
    pointer-events: none;
  }

  .heads,
  .row {
    display: grid;
    grid-template-columns: var(--parts);
    align-items: center;
  }

  .heads {
    padding: 0 0.875rem;
    margin-bottom: 0.25rem;
  }

  .first {
    grid-column: 2;
  }

  .colsort {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    min-height: 2rem;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 0.8125rem;
    white-space: nowrap;
    cursor: pointer;
  }

  .colsort.still {
    cursor: default;
  }

  button.colsort:hover,
  .colsort.on {
    color: var(--ink);
  }

  .colsort.on {
    font-weight: 600;
  }

  .colsort :global(.icon) {
    width: 0.875rem;
    height: 0.875rem;
    stroke-width: 2;
  }

  .cell {
    overflow: hidden;
    color: var(--muted);
    font-size: 0.8125rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .cell.sorted {
    color: var(--ink);
  }

  /* Fills as a card nears mastered, and turns mastered's green there. */
  .known {
    display: inline-block;
    width: 1.75rem;
    height: 0.3125rem;
    margin-inline-end: 0.3125rem;
    border-radius: 999px;
    background: var(--rule);
    overflow: hidden;
    vertical-align: 0.0625rem;
  }

  .known i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--learn);
  }

  .known.full i {
    background: var(--done);
  }

  .row {
    width: 100%;
    height: 100%;
    padding: 0 0.875rem;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: pointer;
  }

  .text {
    display: grid;
    min-width: 0;
    padding-inline-end: 0.5rem;
  }

  .front,
  .detail {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .front {
    font-size: 0.9375rem;
  }

  .detail {
    color: var(--muted);
    font-size: 0.78125rem;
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
