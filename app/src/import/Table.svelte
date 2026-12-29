<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The import as one table (decision 187): a row for everything, then each
     deck and card, with where it goes, its type, how its text is read and
     its tags. A choice on a row holds for all inside it; one further in
     holds over it. -->
<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { CardRow, DeckRow, ImportPlan, RowTag, TableCell, Tick } from "../core/api";
  import { kindOf } from "../editor/draft";
  import Icon from "../nav/Icon.svelte";
  import { NO_COLLECTION } from "../nav/page-names";
  import CardLook from "./CardLook.svelte";
  import CardPages from "./CardPages.svelte";
  import { EVERYTHING, rowId, setOn, tick, type RowRef } from "./choices";
  import type { ImportFlow } from "./flow.svelte";
  import { COLUMN_WORDS, type Column, type OpenMenu } from "./menu";
  import RowMenu from "./RowMenu.svelte";
  import { fitting } from "./tag-fit";
  import TickBox from "./TickBox.svelte";
  import { n, plural, stateWords, TEXT_WORDS } from "./words";

  const { flow, plan }: { flow: ImportFlow; plan: ImportPlan } = $props();

  /** The decks opened, by `rowId`. */
  const open = new SvelteSet<string>();
  /** The card whose look shows, by `rowId`. */
  let looking = $state<string | null>(null);
  let menu = $state.raw<OpenMenu | null>(null);

  interface Deck {
    readonly row: DeckRow;
    readonly ref: RowRef;
    readonly id: string;
    readonly inside: Deck[];
  }

  /** The top decks, each holding those inside it: a deck's row comes after the one it is in. */
  const decks = $derived.by(() => {
    // eslint-disable-next-line svelte/prefer-svelte-reactivity -- made and let go in one pass
    const byId = new Map<string, Deck>();
    const tops: Deck[] = [];
    for (const row of plan.rows.slice(1)) {
      const ref: RowRef = { path: row.path, card: null };
      const deck: Deck = { row, ref, id: rowId(ref), inside: [] };
      byId.set(deck.id, deck);
      (byId.get(rowId({ path: row.path.slice(0, -1), card: null }))?.inside ?? tops).push(deck);
    }
    return tops;
  });
  const all = $derived(plan.rows[0]);
  const columns = $derived((["collection", "kind", "text", "tags"] as const).filter((c) => c !== "text" || all?.text !== null));

  // A file of one deck opens on what is in it, once: from then on it's as it was left.
  let begun = false;
  $effect.pre(() => {
    const [only, ...others] = decks;
    if (begun || only === undefined) return;
    begun = true;
    if (others.length === 0 && only.inside.length > 0) open.add(only.id);
  });

  const toggle = (id: string) => (open.has(id) ? open.delete(id) : open.add(id));

  function press(event: MouseEvent, ref: RowRef, column: Column, name: string, card: CardRow | null) {
    menu = { ref, column, name, card, from: event.currentTarget as HTMLElement };
  }

  // Which sides have more columns, shown by an arrow, a fade and a deeper edge.
  let scroller: HTMLElement;
  let before = $state(false);
  let after = $state(false);

  function cue() {
    before = scroller.scrollLeft > 2;
    after = scroller.scrollLeft < scroller.scrollWidth - scroller.clientWidth - 2;
  }

  /** The next column over, or the one before. */
  function slide(way: 1 | -1) {
    const [name, ...rest] = [...scroller.querySelectorAll<HTMLElement>("[role=columnheader]")];
    // The names stay put, unless the text is too large for the rest beside them.
    const pinned = name !== undefined && getComputedStyle(name).position === "sticky" ? name.offsetWidth : 0;
    const stops = [0, ...rest.map((head) => head.offsetLeft - pinned)];
    const at = scroller.scrollLeft;
    const to = way > 0 ? stops.find((s) => s > at + 4) : stops.reverse().find((s) => s < at - 4);
    if (to !== undefined) scroller.scrollTo({ left: to, behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  }

  $effect(() => {
    const sized = new ResizeObserver(cue);
    sized.observe(scroller);
    return () => sized.disconnect();
  });

  function toCard(key: string) {
    scroller.querySelector<HTMLElement>(`[data-card-row="${CSS.escape(key)}"] [data-look]`)?.focus();
  }

  /** How many rows inside differ, in words. */
  const differs = (cell: TableCell<unknown>) => (cell.differ === 0 ? "" : `${n(cell.differ)} ${cell.differ === 1 ? "differs" : "differ"}`);
  /** A cell's value read out, with what is marked beside it. */
  const spoken = (words: string, ...marks: string[]) => [words, ...marks.filter((mark) => mark !== "")].join(", ");

  const named = (row: DeckRow) => row.path.at(-1) ?? "Everything";
  /** A row's name with where it is, read out: "Past, in Verbs". */
  const full = (row: DeckRow) => (row.path.length > 1 ? `${named(row)}, in ${row.path.at(-2) ?? ""}` : named(row));
</script>

{#snippet value(cell: TableCell<unknown>, words: string)}
  <span class="words" dir="auto">{cell.value === null ? "Mixed" : words}</span>
  {#if cell.differ > 0}<small>{differs(cell)}</small>{/if}
{/snippet}

{#snippet chips(tags: readonly RowTag[], count: number)}
  {@const shown = fitting(tags.map((t) => t.name), count)}
  {#each tags.slice(0, shown) as tag (tag.name)}<span class="chip" class:here={tag.added === "here"} dir="auto">{tag.name}</span>{/each}
  {#if count > shown}<small>+{n(count - shown)}</small>{/if}
  {#if count === 0}<span class="add"><Icon name="plus" /></span>{/if}
{/snippet}

{#snippet cell(ref: RowRef, column: Column, name: string, card: CardRow | null, off: boolean, isSet: boolean, words: string, body: import("svelte").Snippet)}
  <div class="cell {column}" role="cell">
    <button type="button" class="value" class:set={isSet} disabled={off} aria-haspopup="dialog" aria-label="{COLUMN_WORDS[column]} for {name}: {words}" data-cell={column} onclick={(e) => press(e, ref, column, name, card)}>{@render body()}</button>
  </div>
{/snippet}

{#snippet box(ref: RowRef, state: Tick, name: string, disabled = false, behind = false)}
  <TickBox tick={state} label="Bring in {name}" {disabled} planning={flow.planning || behind} ontick={(on) => void flow.choose((choices) => tick(choices, ref, on))} />
{/snippet}

{#snippet deckRow(row: DeckRow, ref: RowRef, deck: Deck | null)}
  {@const off = row.tick === "off"}
  {@const stays = off || row.takes === 0}
  {@const name = full(row)}
  {@const own = setOn(flow.choices, ref)}
  {@const into = row.collection.value === null ? null : plan.collections[row.collection.value]}
  {@const isNew = into?.id === null && into.name !== null && (row.collection.set || deck === null)}
  {@const intoWords = into ? (into.name ?? NO_COLLECTION) : "Mixed"}
  {@const kindWords = row.kind.value === null ? "Mixed" : kindOf(row.kind.value).name}
  {@const tagWords = row.tags.map((t) => t.name).join(", ")}
  <div class="row" class:all={deck === null} class:top={row.path.length === 1} class:deep={row.path.length > 3} class:off role="row" data-row={row.path.join("/")}>
    <div class="cell name" role="rowheader" style:--depth={Math.max(0, row.path.length - 1)}>
      {@render box(ref, row.tick, name)}
      {#if deck && row.total > 0}
        <button type="button" class="open" aria-expanded={open.has(deck.id)} aria-label="{name}: {deck.inside.length > 0 ? `${plural(deck.inside.length, "deck")} inside` : "its cards"}" data-open-deck onclick={() => toggle(deck.id)}>
          <span class="caret" class:on={open.has(deck.id)}><Icon name="chevron" /></span><b dir="auto">{named(row)}</b>
          {#if deck.inside.length > 0}<small><Icon name="stack" />{n(deck.inside.length)}</small>{/if}
        </button>
      {:else}<b class="open">{named(row)}</b>{/if}
    </div>
    <div class="cell number" role="cell" title="{n(row.cards)} of {plural(row.total, "card")} come in" data-row-cards>{n(row.cards)}</div>
    {#snippet collection()}{#if into?.name !== null}<Icon name="folder" />{/if}{@render value(row.collection, intoWords)}{#if isNew && row.collection.differ === 0}<em>New</em>{/if}{/snippet}
    {@render cell(ref, "collection", name, null, off || row.fresh === 0, own.collection !== undefined, spoken(intoWords, isNew ? "New" : "", differs(row.collection)), collection)}
    {#snippet kind()}{@render value(row.kind, row.kind.value === null ? "" : kindOf(row.kind.value).name)}{/snippet}
    {@render cell(ref, "kind", name, null, stays, own.kind !== undefined, spoken(kindWords, differs(row.kind)), kind)}
    {#if row.text}
      {@const text = row.text}
      {#snippet reads()}{@render value(text, text.value === null ? "" : TEXT_WORDS[text.value])}{/snippet}
      {@render cell(ref, "text", name, null, stays, own.text !== undefined, spoken(text.value === null ? "Mixed" : TEXT_WORDS[text.value], differs(text)), reads)}
    {:else if columns.includes("text")}<div class="cell" role="cell"></div>{/if}
    {#snippet tags()}{@render chips(row.tags, row.tagCount)}{/snippet}
    {@render cell(ref, "tags", name, null, stays, false, row.tagCount === 0 ? "none" : `${tagWords}${row.tagCount > row.tags.length ? ` and ${n(row.tagCount - row.tags.length)} more` : ""}`, tags)}
  </div>
{/snippet}

{#snippet deckRows(deck: Deck)}
  {@render deckRow(deck.row, deck.ref, deck)}
  {#if open.has(deck.id)}
    {#each deck.inside as inside (inside.id)}{@render deckRows(inside)}{/each}
    {#if deck.row.own > 0}
      <CardPages {flow} path={deck.row.path} own={deck.row.own} onmore={(first) => toCard(first.key)}>
        {#snippet row(card, behind)}{@render cardRow(card, deck, behind)}{/snippet}
        {#snippet rest(next, more, failed)}
          <div class="row more" role="row">
            <div class="cell name" role="cell" style:--depth={deck.row.path.length}>
              {#if failed}<span class="note" role="alert">These cards couldn't be read.</span>{:else}<button type="button" class="link" onclick={more} data-more-cards>Show {n(next)} more</button>{/if}
            </div>
          </div>
        {/snippet}
      </CardPages>
    {/if}
  {/if}
{/snippet}

{#snippet cardRow(card: CardRow, deck: Deck, behind: boolean)}
  {@const ref = { path: deck.row.path, card: card.key }}
  {@const id = rowId(ref)}
  {@const name = card.front !== "" ? card.front : card.kind === "picture" ? "Picture" : "A card with nothing on the front"}
  {@const skipped = card.state === "skipped"}
  {@const off = !card.included || skipped}
  {@const stays = off || !card.takes}
  {@const own = setOn(flow.choices, ref)}
  <div class="row card" class:off role="row" data-card-row={card.key}>
    <div class="cell name" role="rowheader" style:--depth={deck.row.path.length}>
      {@render box(ref, card.included && !skipped ? "on" : "off", name, skipped, behind)}
      <button type="button" class="open" aria-expanded={looking === id} onclick={() => (looking = looking === id ? null : id)} data-look><span class="line" dir="auto">{name}</span></button>
    </div>
    <div class="cell number" role="cell"></div>
    <div class="cell state" role="cell" data-card-state>{stateWords(card, plan)}</div>
    {#snippet kind()}<span class="words">{kindOf(card.kind).name}</span>{/snippet}
    {@render cell(ref, "kind", name, card, !card.included || !card.takes || card.kind === "picture", own.kind !== undefined, kindOf(card.kind).name, kind)}
    {#if card.text !== null}
      {@const words = TEXT_WORDS[card.text]}
      {#snippet reads()}<span class="words">{words}</span>{/snippet}
      {@render cell(ref, "text", name, card, stays, own.text !== undefined, words, reads)}
    {:else if columns.includes("text")}<div class="cell" role="cell"></div>{/if}
    {#snippet tags()}{@render chips(card.tags, card.tagCount)}{/snippet}
    {@render cell(ref, "tags", name, card, stays, false, card.tagCount === 0 ? "none" : card.tags.map((t) => t.name).join(", "), tags)}
  </div>
  {#if looking === id}
    <div class="under" role="row"><div class="held" role="cell"><CardLook {flow} path={deck.row.path} card={card.key} onclose={() => {
      looking = null;
      toCard(card.key);
    }} /></div></div>
  {/if}
{/snippet}

<div class="frame" class:before class:after data-import-table>
  <div class="scroll" class:without-text={!columns.includes("text")} role="table" aria-label="What comes in" bind:this={scroller} onscroll={cue}>
    <div class="row head" role="row">
      <div class="cell name" role="columnheader">Deck</div>
      <div class="cell number" role="columnheader">Cards</div>
      {#each columns as column (column)}<div class="cell" role="columnheader">{COLUMN_WORDS[column]}</div>{/each}
    </div>
    {#if all}{@render deckRow(all, EVERYTHING, null)}{/if}
    {#each decks as deck (deck.id)}{@render deckRows(deck)}{/each}
  </div>
  {#if before}<button type="button" class="side back" aria-label="Show the columns before" onclick={() => slide(-1)}><Icon name="back" /></button>{/if}
  {#if after}<button type="button" class="side on" aria-label="Show more columns" onclick={() => slide(1)}><Icon name="chevron" /></button>{/if}
  <i class="fade" aria-hidden="true"></i>
</div>
{#if menu}<RowMenu {flow} {plan} {menu} onclose={() => (menu = null)} />{/if}

<style>
  .frame {
    --head: 2.25rem;
    position: relative;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  .scroll,
  .side {
    --pin: 15rem;
  }

  .scroll {
    --name: minmax(var(--pin), 1fr);
    --columns: var(--name) 4rem 11.5rem 8rem 8rem 11rem;
    --least: 57.5rem;
    position: relative;
    overflow-x: auto;
    overscroll-behavior-x: contain;
    scroll-padding-inline-start: var(--pin);
    scrollbar-width: thin;
  }

  .scroll.without-text {
    --columns: var(--name) 4rem 11.5rem 8rem 11rem;
    --least: 49.5rem;
  }

  .row {
    display: grid;
    grid-template-columns: var(--columns);
    min-width: var(--least);
    min-height: 2.5rem;
  }

  .row.top,
  .row.all {
    min-height: 3rem;
  }

  .row.top {
    border-top: 1px solid var(--rule);
  }

  .cell {
    display: flex;
    align-items: center;
    min-width: 0;
  }

  .head {
    min-height: var(--head);
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .head .cell:not(.name, .number) {
    padding-inline-start: 0.625rem;
  }

  .all,
  .all .name {
    background: var(--soft);
  }

  /* The deck's name stays put while the other columns go by. */
  .name {
    position: sticky;
    left: 0;
    z-index: 1;
    gap: 0.625rem;
    /* Set in only so far, so a deck many levels in still has room for its name. */
    padding-inline: calc(1rem + min(var(--depth, 0), 4) * 1.375rem) 0.5rem;
    background: var(--surface);
  }

  .all .name {
    background: var(--soft);
  }

  .name::after {
    content: "";
    position: absolute;
    inset: 0 -0.75rem 0 auto;
    width: 0.75rem;
    background: linear-gradient(to right, color-mix(in srgb, var(--ink) 12%, transparent), transparent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.15s;
  }

  .before .name::after {
    opacity: 1;
  }

  .open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 0.375rem;
    min-width: 0;
    min-height: 2.25rem;
    padding: 0;
    border: 0;
    background: none;
    text-align: start;
  }

  button.open {
    cursor: pointer;
  }

  .open b,
  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row:not(.top, .all) .open b {
    font-weight: 400;
  }

  .open small {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 0.1875rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .open small :global(.icon) {
    width: 0.9375rem;
    height: 0.9375rem;
  }

  .caret {
    display: inline-flex;
    flex: none;
    color: var(--muted);
  }

  .caret.on {
    transform: rotate(90deg);
  }

  .caret :global(.icon) {
    width: 1rem;
    height: 1rem;
  }

  .number {
    justify-content: end;
    padding-inline-end: 0.5rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .state {
    padding-inline-start: 0.625rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .value {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    width: calc(100% - 0.25rem);
    min-height: 2rem;
    padding: 0 0.625rem;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font-size: 0.875rem;
    text-align: start;
    overflow: hidden;
    cursor: pointer;
  }

  .value:not(:disabled):hover {
    background: var(--select);
  }

  .value:disabled {
    cursor: default;
  }

  /* Chosen here, not followed from above: filled, darker and bolder. */
  .value.set {
    background: var(--sunk);
    color: var(--ink);
    font-weight: 600;
  }

  .all .value.set {
    background: var(--surface);
    box-shadow: inset 0 0 0 1px var(--rule);
  }

  .value :global(.icon) {
    width: 1rem;
    height: 1rem;
    color: var(--muted);
  }

  .words {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .value small {
    flex: none;
    margin-inline-start: auto;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 400;
  }

  em {
    flex: none;
    margin-inline-start: auto;
    padding: 0 0.4375rem;
    border-radius: 999px;
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--muted);
    font-size: 0.75rem;
    font-style: normal;
    font-weight: 500;
    line-height: 1.1875rem;
  }

  .tags .value {
    gap: 0.25rem;
  }

  .tags small {
    margin-inline-start: 0.125rem;
  }

  .chip {
    flex: none;
    padding: 0 0.5rem;
    border-radius: 999px;
    box-shadow: inset 0 0 0 1px var(--rule);
    color: var(--muted);
    font-size: 0.8125rem;
    line-height: 1.5rem;
    white-space: nowrap;
  }

  /* The first may be too long for the cell on its own. */
  .chip:first-child {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .chip.here {
    background: var(--select);
    box-shadow: none;
    color: var(--ink);
    font-weight: 500;
  }

  .add {
    display: flex;
  }

  .off .value {
    opacity: 0.5;
  }

  .off .open {
    color: var(--muted);
  }

  .more .name {
    font-size: 0.875rem;
  }

  .link {
    min-height: 2.25rem;
    padding: 0;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }

  .note {
    color: var(--muted);
  }

  .under {
    min-width: var(--least);
  }

  /* As wide as what shows, wherever the columns are. */
  .held {
    position: sticky;
    left: 0;
    z-index: 3;
    width: min(100%, 100cqi);
  }

  .frame {
    container-type: inline-size;
  }

  .side {
    position: absolute;
    top: 0;
    z-index: 3;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 2.25rem;
    height: var(--head);
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
  }

  .side.on {
    right: 0;
    background: linear-gradient(to right, transparent, var(--surface) 40%);
  }

  .side.back {
    left: calc(var(--pin) - 2.25rem);
  }

  .side :global(.icon) {
    width: 1.125rem;
    height: 1.125rem;
    stroke-width: 2.2;
  }

  .fade {
    position: absolute;
    inset: 0 0 0 auto;
    z-index: 2;
    width: 3rem;
    background: linear-gradient(to right, transparent, var(--surface) 92%);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.15s;
  }

  .after .fade {
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .fade,
    .name::after {
      transition: none;
    }
  }

  :global(.app:not(.wide)) .frame {
    --head: 2.75rem;
  }

  /* Half the frame at most: on a narrow phone the columns need the rest. */
  :global(.app:not(.wide)) :is(.scroll, .side) {
    --pin: min(11.75rem, 52cqi);
  }

  :global(.app:not(.wide)) .scroll {
    --name: var(--pin);
    --columns: var(--name) 3.75rem 9rem 8rem 8rem var(--last);
    --least: calc(var(--pin) + 28.75rem + var(--last));
    /* The last column fills what shows beside the names, so scrolling ends on it. */
    --last: clamp(7rem, 100cqi - var(--pin), 11rem);
    scroll-snap-type: x mandatory;
  }

  :global(.app:not(.wide)) .scroll.without-text {
    --columns: var(--name) 3.75rem 9rem 8rem var(--last);
    --least: calc(var(--pin) + 20.75rem + var(--last));
  }

  :global(.app:not(.wide)) .head .cell:not(.name) {
    scroll-snap-align: start;
  }

  :global(.app:not(.wide)) .side {
    width: 2.75rem;
  }

  :global(.app:not(.wide)) .side.back {
    left: calc(var(--pin) - 2.75rem);
  }

  :global(.app:not(.wide)) .row {
    min-height: 2.75rem;
  }

  :global(.app:not(.wide)) .name {
    gap: 0.5rem;
    padding-inline: calc(0.75rem + min(var(--depth, 0), 3) * min(0.75rem, 2.5cqi)) 0.25rem;
    box-shadow: 1px 0 0 var(--rule);
  }

  :global(.app:not(.wide)) :is(.open, .value, .link) {
    min-height: 2.75rem;
  }

  :global(.app:not(.wide)) .collection .value > :global(.icon) {
    display: none;
  }

  /* Many levels in, or little room for the text's size: the name needs it more than how many decks are inside. */
  :global(.app:not(.wide)) .deep .open small {
    display: none;
  }

  @container (max-width: 20rem) {
    .open small {
      display: none;
    }
  }

  /* Text so large there's no room beside the names: they take the width, and go by with the rest. */
  @container (max-width: 14rem) {
    :global(.app:not(.wide)) :is(.scroll, .side) {
      --pin: 100cqi;
    }

    :global(.app:not(.wide)) .scroll {
      --last: 100cqi;
      scroll-padding-inline-start: 0;
    }

    :global(.app:not(.wide)) .name {
      position: static;
      box-shadow: none;
    }

    .name::after {
      display: none;
    }

    :global(.app:not(.wide)) .side.back {
      left: 0;
      background: linear-gradient(to left, transparent, var(--surface) 40%);
    }
  }
</style>
