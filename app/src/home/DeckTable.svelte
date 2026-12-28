<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Decks as a table (decision 113): one row per deck, the tree in the first
     column only, expanded as the piles are. Beside the names stand as many
     of Due, New, Mastered and Learn by as there is room for, the sorted
     column before any other: on a phone Due and New, or Due and the sorted
     one. Each column's head sorts by it. While decks are being chosen, a
     tick leads each row, and the arrow follows the name. -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";
  import { agoWords } from "./ago";
  import { ticked } from "../list/ticked";
  import type { Choosing } from "./choosing.svelte";
  import { columnsFor, WIDTH_REM, type Column } from "./columns";
  import ProgressBar from "./ProgressBar.svelte";
  import { SORT_KEYS, type SortChoice, type SortKey } from "./sort";
  import type { TreeNode } from "./tree";

  interface Props {
    nodes: readonly TreeNode[];
    /** The collection's name, for the table's own. */
    label: string;
    sort: SortChoice;
    onsort: (choice: SortChoice) => void;
    isExpanded: (id: string) => boolean;
    ontoggle: (id: string) => void;
    onopen: (id: string, from: HTMLElement) => void;
    /** Whether any deck on the page has a learn-by date: without one the column is empty. */
    dated: boolean;
    /** Now, in ms: "Today" and "Yesterday" count from its day. */
    now: number;
    /** Decks are being chosen: a press ticks one instead of opening it. */
    choosing?: Choosing | null;
  }

  const { nodes, label, sort, onsort, isExpanded, ontoggle, onopen, dated, now, choosing = null }: Props = $props();

  /**
   * A tree grid's keys, on a row's buttons: Up and Down go row to row, Home
   * and End to the first and last, Right opens a row and then steps into it,
   * Left closes it and then steps out to the row it is inside.
   */
  function keys(event: KeyboardEvent) {
    const table = event.currentTarget as HTMLElement;
    const row = (event.target as HTMLElement).closest<HTMLElement>("[data-row]");
    if (!row || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const all = [...table.querySelectorAll<HTMLElement>("[data-row]")];
    const at = all.indexOf(row);
    const id = row.dataset["row"] ?? "";
    const level = Number(row.getAttribute("aria-level"));
    const expanded = row.getAttribute("aria-expanded");
    let to: HTMLElement | undefined;
    switch (event.key) {
      case "ArrowDown":
        to = all[at + 1];
        break;
      case "ArrowUp":
        to = all[at - 1];
        break;
      case "Home":
        to = all[0];
        break;
      case "End":
        to = all.at(-1);
        break;
      case "ArrowRight":
        if (expanded === "false") ontoggle(id);
        else if (expanded === "true") to = all[at + 1];
        break;
      case "ArrowLeft":
        if (expanded === "true") ontoggle(id);
        else to = all.slice(0, at).reverse().find((r) => Number(r.getAttribute("aria-level")) < level);
        break;
      default:
        return;
    }
    event.preventDefault();
    to?.querySelector<HTMLElement>("[data-deck], [data-choose]")?.focus();
  }
  const HEADS: Record<Column, string> = { due: "Due", new: "New", cards: "Cards", mastered: "Mastered", studied: "Last studied", changed: "Last changed", learnBy: "Learn by" };
  /** The table's width and ten rem, in px, kept up to date as the window or the text size changes. */
  let width = $state(0);
  let tenRem = $state(0);
  const columns = $derived(columnsFor({ key: sort.key, dated, width: width > 0 && tenRem > 0 ? (10 * width) / tenRem : Infinity }));
  /** The rows in order, each with its depth and place among its siblings. */
  const rows = $derived.by(() => {
    const out: { node: TreeNode; depth: number; at: number; of: number }[] = [];
    const walk = (level: readonly TreeNode[], depth: number) => {
      level.forEach((node, i) => {
        out.push({ node, depth, at: i + 1, of: level.length });
        if (node.children.length > 0 && isExpanded(node.deck.id)) walk(node.children, depth + 1);
      });
    };
    walk(nodes, 0);
    return out;
  });
  const n = (count: number) => count.toLocaleString("en-AU");
  const step = (level: number) => Math.max(0.5, 1.25 - 0.25 * (level - 1));
  const indent = (depth: number) => Array.from({ length: depth }, (_, j) => step(j + 1)).reduce((a, b) => a + b, 0);
  const rising = $derived(SORT_KEYS[sort.key].rising === (sort.way === "usual"));
  const ago = (at: number | null) => agoWords(at, now);

  function cell(node: TreeNode, key: Column): string {
    const t = node.totals;
    switch (key) {
      case "due":
        return t.total > 0 ? n(t.dueCards) : "";
      case "new":
        return t.total > 0 ? n(t.fresh) : "";
      case "cards":
        return n(t.total);
      case "mastered":
        return t.total > 0 ? `${String(Math.round((100 * t.mastered) / t.total))}%` : "No cards";
      case "studied":
        return ago(t.lastStudied);
      case "changed":
        return ago(t.changed);
      case "learnBy":
        return t.learnBy === null ? "" : new Date(`${t.learnBy}T00:00`).toLocaleDateString("en-AU", { day: "numeric", month: "short" });
    }
  }

  function sortBy(key: SortKey) {
    onsort(sort.key === key ? { key, way: sort.way === "usual" ? "reversed" : "usual" } : { key, way: "usual" });
  }

  function doneToday(node: TreeNode): boolean {
    const t = node.totals;
    return t.dueCards + t.fresh === 0 && t.reviewedToday > 0;
  }
</script>

{#snippet arrow(node: TreeNode, open: boolean)}
  {@const kids = node.children.length}
  <button class="expand" data-expand={node.deck.id} aria-expanded={open} aria-label="{node.deck.name}: {kids === 1 ? "1 deck" : `${n(kids)} decks`} inside" onclick={() => ontoggle(node.deck.id)}><Icon name="chevron" /></button>
{/snippet}

{#snippet head(key: SortKey, text: string)}
  {@const on = sort.key === key}
  {@const ways = SORT_KEYS[key].ways}
  <span role="columnheader" class:tnum={key !== "name"} aria-sort={on ? (rising ? "ascending" : "descending") : "none"}>
    <button class="colsort" class:on data-sort-column={key} title={on ? `${ways[sort.way === "usual" ? 0 : 1]}. Select to switch to ${ways[sort.way === "usual" ? 1 : 0].toLowerCase()}` : `Sort by ${SORT_KEYS[key].label.toLowerCase()}`} onclick={() => sortBy(key)}>
      {#if on}<Icon name={rising ? "up" : "down"} />{/if}{text}
    </button>
  </span>
{/snippet}

<span class="rem" aria-hidden="true" bind:clientWidth={tenRem}></span>
<div class="table" role="treegrid" tabindex="-1" aria-label={label} onkeydown={keys} data-deck-table bind:clientWidth={width} style:--cols={columns.map((k) => `${String(WIDTH_REM[k])}rem`).join(" ")}>
  <div class="trow headrow" role="row">
    {@render head("name", "Deck")}
    {#each columns as key (key)}{@render head(key, HEADS[key])}{/each}
  </div>
  {#each rows as { node, depth, at, of } (node.deck.id)}
    {@const kids = node.children.length}
    {@const open = isExpanded(node.deck.id)}
    <div class="trow" role="row" data-row={node.deck.id} aria-level={depth + 1} aria-posinset={at} aria-setsize={of} aria-expanded={kids > 0 ? open : undefined}>
      <div class="tname" class:choosing role="gridcell" style:--indent="{indent(depth).toFixed(2)}rem">
        {#if choosing}
          {@const mark = choosing.mark(node.deck.id)}
          <label class="choose" title={mark.goesWith === null ? node.deck.name : `${node.deck.name} goes with ${mark.goesWith}`}>
            <input use:ticked={{ tick: mark.tick, waiting: false }} class="tick-box" type="checkbox" aria-disabled={mark.goesWith !== null} onclick={(e) => mark.goesWith !== null && e.preventDefault()} aria-label={node.deck.name} data-choose={node.deck.id} onchange={(e) => choosing.choose([node.deck.id], e.currentTarget.checked)} />
            <span class="name" data-name dir="auto">{node.deck.name}</span>
          </label>
          {#if kids > 0}{@render arrow(node, open)}{/if}
        {:else}
          {#if kids > 0}{@render arrow(node, open)}{:else}<span></span>{/if}
          <button class="open" data-deck={node.deck.id} title={node.deck.name} onclick={(e) => onopen(node.deck.id, e.currentTarget)}><span class="name" data-name dir="auto">{node.deck.name}</span></button>
        {/if}
      </div>
      {#each columns as key (key)}
        <span class="tnum" class:muted={!(key === "due" && node.totals.dueCards > 0) && key !== sort.key} class:sorted={key === sort.key} role="gridcell" data-cell={key}>
          {#if key === "due" && node.totals.dueCards === 0 && doneToday(node)}
            <span class="tick" role="img" aria-label="Done today"><Icon name="tick" /></span>
          {:else if key === "mastered" && node.totals.total > 0}
            <span class="mini"><ProgressBar mastered={node.totals.mastered} learning={node.totals.learning} fresh={node.totals.unreviewed} total={node.totals.total} />{cell(node, key)}</span>
          {:else}
            {cell(node, key)}
          {/if}
        </span>
      {/each}
    </div>
  {/each}
</div>

<style>
  .rem {
    position: fixed;
    width: 10rem;
    height: 0;
    visibility: hidden;
    pointer-events: none;
  }

  .table {
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  .trow {
    display: grid;
    grid-template-columns: minmax(0, 1fr) var(--cols);
    align-items: center;
    min-height: 2.875rem;
    box-shadow: inset 0 -1px 0 var(--rule);
  }

  .trow:last-child {
    box-shadow: none;
  }

  .headrow {
    min-height: 2.25rem;
    background: var(--soft);
    color: var(--muted);
    font-size: 0.8125rem;
  }

  /* Each head's word sits over its column's: the names past the expand
     column, the rest at the cells' end edge. Its button reaches further. */
  .headrow > span {
    padding-inline: 0 0.375rem;
    font-size: inherit;
  }

  .headrow > span:first-child {
    padding-inline-start: 2.25rem;
  }

  /* The arrow follows the name, and comes before a word set at the end edge. */
  .headrow > span:first-child :global(.icon) {
    order: 1;
  }

  .colsort {
    display: inline-flex;
    align-items: center;
    gap: 0.25rem;
    min-height: 2.25rem;
    padding: 0 0.5rem;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font: inherit;
    white-space: nowrap;
    cursor: pointer;
  }

  .colsort:hover,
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

  .tname {
    display: grid;
    grid-template-columns: 2.75rem minmax(0, 1fr);
    align-items: stretch;
    min-height: 2.875rem;
    padding-inline-start: var(--indent, 0);
  }

  .tname.choosing {
    grid-template-columns: minmax(0, 1fr) auto;
  }

  .choose {
    display: grid;
    grid-template-columns: 2.75rem minmax(0, 1fr);
    align-items: center;
    min-width: 0;
    cursor: pointer;
  }

  .choose .tick-box {
    justify-self: center;
  }

  .choose .tick-box[aria-disabled="true"] {
    opacity: 0.45;
    cursor: default;
  }

  .choosing .expand {
    width: 2.75rem;
  }

  .expand {
    display: grid;
    place-content: center;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  .expand:hover {
    color: var(--ink);
  }

  .expand :global(.icon) {
    width: 0.875rem;
    height: 0.875rem;
    stroke-width: 2.2;
  }

  .expand[aria-expanded="true"] :global(.icon) {
    transform: rotate(90deg);
  }

  .open {
    display: grid;
    align-items: center;
    min-width: 0;
    padding: 0.4rem 0.5rem 0.4rem 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: pointer;
  }

  .open:hover .name {
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  .name {
    overflow: hidden;
    font-weight: 500;
    font-size: 0.9375rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tnum {
    padding: 0 0.875rem;
    font-variant-numeric: tabular-nums;
    font-size: 0.9375rem;
    text-align: end;
  }

  .tnum.muted {
    color: var(--muted);
    font-size: 0.84375rem;
  }

  .tnum.sorted {
    color: var(--ink);
  }

  /* A small bar beside mastered % (decision 126). */
  .mini {
    display: inline-flex;
    align-items: center;
    gap: 0.4375rem;
    --bar-width: 2.5rem;
  }

  .tick {
    display: inline-flex;
    vertical-align: middle;
    color: var(--spent);
  }

  .tick :global(.icon) {
    width: 1.125rem;
    height: 1.125rem;
    stroke-width: 2.2;
  }
</style>
