<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A long list of cards, drawn only near the screen. Rows are one fixed
     height, so where each sits needs no measuring; their pages come from
     `PageCache`. The page around it scrolls. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { BrowseRow } from "../core/api";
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
    onopen: (row: BrowseRow, from: HTMLElement) => void;
    /** How many rows match: `null` until the first page answers. */
    count?: number | null;
    /** Whether the last read failed. */
    failed?: boolean;
  }

  let { source, changes, label, deckName = null, onopen, count = $bindable(null), failed = $bindable(false) }: Props = $props();

  const ROW_REM = 3.25;
  /** Rows drawn beyond each edge of the screen. */
  const EXTRA = 8;

  let list: HTMLElement;
  let version = $state(0);
  let rowPx = $state(52);
  let firstSeen = $state(0);
  let seen = $state(20);
  const cache = $derived(new PageCache(source, () => (version += 1)));
  const total = $derived.by(() => {
    void version;
    return cache.total ?? 0;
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

<div class="list" role="list" aria-label={label} data-card-list bind:this={list} style:height="{total * rowPx}px" aria-busy={loading}>
  {#each rows as { index, row } (index)}
    <div class="slot" role="listitem" aria-setsize={total} aria-posinset={index + 1} data-row style:transform="translateY({index * rowPx}px)" style:height="{rowPx}px">
      {#if row}
        <button class="row" data-card={row.id} data-state={row.state} onclick={(e) => onopen(row, e.currentTarget)}>
          <StateMark state={row.state} />
          <span class="text">
            <span class="front" data-front dir="auto">{row.front || "(empty front)"}</span>
            <span class="sr">{STATE_NAMES[row.state]}. </span>
            {#if deckName}<span class="detail" data-row-detail><span data-row-deck dir="auto">{deckName(row.deck)}</span></span>{/if}
          </span>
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

  .row {
    display: flex;
    align-items: center;
    gap: 0.75rem;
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
