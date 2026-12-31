<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The import as one table (decision 187): a row for everything, then each
     deck and card, with where it goes, its type, how its text is read and
     its tags. A choice on a row holds for all inside it; one further in
     holds over it. -->
<script lang="ts">
  import type { CardRow, DeckRow, ImportPlan, RowTag, TableCell, Tick } from "../core/api";
  import { kindOf } from "../editor/draft";
  import Icon from "../nav/Icon.svelte";
  import { NO_COLLECTION } from "../nav/page-names";
  import CardLook from "./CardLook.svelte";
  import CardPages from "./CardPages.svelte";
  import { EVERYTHING, rowId, setOn, type RowRef } from "./choices";
  import DeckName from "./DeckName.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import Frame from "./Frame.svelte";
  import { COLUMN_WORDS, type Column, type OpenMenu } from "./menu";
  import MoreRow from "./MoreRow.svelte";
  import RowMenu from "./RowMenu.svelte";
  import { tickCard, tickDeck } from "./settle";
  import { fitting } from "./tag-fit";
  import TickBox from "./TickBox.svelte";
  import { deckTree, fullName, named, type Deck } from "./tree";
  import { firstOf, type Checking, type ImportView } from "./view.svelte";
  import { checkTitle, n, plural, stateWords, TEXT_WORDS, toCheckWords } from "./words";

  interface Props {
    flow: ImportFlow;
    plan: ImportPlan;
    view: ImportView;
    /** Shows a source type's fields. */
    ontype: (id: string) => void;
    /** Shows a card to check; one opened from a deck's count, with the deck. */
    oncheck: (card: Checking, deck?: readonly string[]) => void;
  }

  const { flow, plan, view, ontype, oncheck }: Props = $props();

  const open = $derived(view.open);
  /** The card whose look shows, by `rowId`. */
  let looking = $state<string | null>(null);
  let menu = $state.raw<OpenMenu | null>(null);
  let table: HTMLElement;

  const decks = $derived(deckTree(plan.rows));
  const all = $derived(plan.rows[0]);
  const columns = $derived((["collection", "kind", "text", "tags"] as const).filter((c) => c !== "text" || all?.text !== null));
  const tracks = $derived(
    columns.includes("text")
      ? { wide: { columns: "var(--name) 4rem 10rem 7.5rem 7rem 9rem", least: "52.5rem" }, phone: { columns: "var(--name) 3.75rem 9rem 8rem 8rem var(--last)", least: "calc(var(--pin) + 28.75rem + var(--last))" } }
      : { wide: { columns: "var(--name) 4rem 10rem 7.5rem 9rem", least: "45.5rem" }, phone: { columns: "var(--name) 3.75rem 9rem 8rem var(--last)", least: "calc(var(--pin) + 20.75rem + var(--last))" } },
  );

  const toggle = (id: string) => (open.has(id) ? open.delete(id) : open.add(id));

  function press(event: MouseEvent, ref: RowRef, column: Column, name: string, card: CardRow | null) {
    menu = { ref, column, name, card, from: event.currentTarget as HTMLElement };
  }

  function toCard(key: string) {
    table.querySelector<HTMLElement>(`[data-card-row="${CSS.escape(key)}"] [data-look]`)?.focus();
  }

  /** How many rows inside differ, in words. */
  const differs = (cell: TableCell<unknown>) => (cell.differ === 0 ? "" : `${n(cell.differ)} ${cell.differ === 1 ? "differs" : "differ"}`);
  /** A cell's value read out, with what is marked beside it. */
  const spoken = (words: string, ...marks: string[]) => [words, ...marks.filter((mark) => mark !== "")].join(", ");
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

{#snippet box(state: Tick, name: string, ontick: (on: boolean) => void, disabled = false, behind = false)}
  <TickBox tick={state} label="Bring in {name}" {disabled} planning={flow.planning || behind} {ontick} />
{/snippet}

{#snippet deckRow(row: DeckRow, ref: RowRef, deck: Deck | null)}
  {@const off = row.tick === "off"}
  {@const stays = off || row.takes === 0}
  {@const name = fullName(row)}
  {@const own = setOn(flow.choices, ref)}
  {@const into = row.collection.value === null ? null : plan.collections[row.collection.value]}
  {@const isNew = into?.id === null && into.name !== null && (row.collection.set || deck === null)}
  {@const intoWords = into ? (into.name ?? NO_COLLECTION) : "Mixed"}
  {@const kindWords = row.kind.value === null ? "Mixed" : kindOf(row.kind.value).name}
  {@const tagWords = row.tags.map((t) => t.name).join(", ")}
  <div class="row" class:all={deck === null} class:top={row.path.length === 1} class:deep={row.path.length > 3} class:asking={deck !== null && row.asks !== null} class:off role="row" data-row={row.path.join("/")}>
    <div class="cell name" role="rowheader" style:--depth={Math.max(0, row.path.length - 1)}>
      {@render box(row.tick, name, (on) => void flow.choose((choices) => tickDeck(choices, plan, row.path, on)))}
      <div class="titled">
        {#if deck && row.total > 0}<DeckName {deck} inside={deck.inside.length} open={open.has(deck.id)} ontoggle={() => toggle(deck.id)} />{:else}<b class="open">{named(row)}</b>{/if}
        {#if deck && row.asks}
          {@const { cards, first } = row.asks}
          <button type="button" class="to-check" aria-label="{toCheckWords(cards)} in {name}" data-check-deck onclick={() => oncheck(firstOf(first), row.path)}><span><b>{n(cards)}</b> to check<Icon name="chevron" /></span></button>
        {/if}
      </div>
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
      <CardPages {flow} page={(from, count) => flow.cards(deck.row.path, from, count)} own={deck.row.own} onmore={(first) => toCard(first.key)}>
        {#snippet row(card, behind)}{@render cardRow(card, deck, behind)}{/snippet}
        {#snippet rest(next, more, failed)}<MoreRow depth={deck.row.path.length} {next} {more} {failed} />{/snippet}
      </CardPages>
    {/if}
  {/if}
{/snippet}

{#snippet cardRow(card: CardRow, deck: Deck, behind: boolean)}
  {@const ref = { path: deck.row.path, card: card.key }}
  {@const id = rowId(ref)}
  {@const name = card.front !== "" ? card.front : card.kind === "picture" ? "Picture" : "A card with nothing on the front"}
  {@const skipped = card.state === "skipped"}
  {@const asks = card.included && card.check?.stands === "asks" ? card.check.why : null}
  {@const off = !card.included || skipped}
  {@const stays = off || !card.takes}
  {@const own = setOn(flow.choices, ref)}
  <div class="row card" class:off role="row" data-card-row={card.key}>
    <div class="cell name" role="rowheader" style:--depth={deck.row.path.length}>
      {@render box(card.included && !skipped ? "on" : "off", name, (on) => void flow.choose((choices) => tickCard(choices, plan, deck.row.path, card, on)), skipped, behind)}
      <button type="button" class="open" aria-expanded={looking === id} onclick={() => (looking = looking === id ? null : id)} data-look><span class="line" dir="auto">{name}</span></button>
    </div>
    <div class="cell number" role="cell"></div>
    {#if asks !== null}
      <div class="cell" role="cell"><button type="button" class="value asks" aria-label="{checkTitle(asks)}: check {name}" data-check-card onclick={() => oncheck({ key: card.key, path: deck.row.path, group: { type: card.type, why: asks } })}>{checkTitle(asks)}</button></div>
    {:else}<div class="cell state" role="cell" data-card-state>{stateWords(card, plan)}</div>{/if}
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

<div bind:this={table}>
  <Frame label="What comes in" wide={tracks.wide} phone={tracks.phone}>
    {#snippet head()}
      <div class="cell name" role="columnheader">Deck</div>
      <div class="cell number" role="columnheader">Cards</div>
      {#each columns as column (column)}<div class="cell" role="columnheader">{COLUMN_WORDS[column]}</div>{/each}
    {/snippet}
    {#if all}{@render deckRow(all, EVERYTHING, null)}{/if}
    {#each decks as deck (deck.id)}{@render deckRows(deck)}{/each}
  </Frame>
</div>
{#if menu}<RowMenu {flow} {plan} {menu} {ontype} onclose={() => (menu = null)} />{/if}

<style>
  .open {
    display: flex;
    flex: 1;
    align-items: center;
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

  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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

  /* Something to put right before it can come in. */
  .value.asks {
    color: var(--ink);
    font-weight: 700;
  }

  /* A name and what is beside it, which goes under it where both don't fit. */
  .titled {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    min-width: 0;
  }

  .to-check {
    display: flex;
    flex: none;
    align-items: center;
    min-height: 1.75rem;
    max-width: 100%;
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
  }

  /* Under a name it starts where the name does, or as near as it fits. */
  .to-check::before {
    flex: 0 999 auto;
    width: 1.375rem;
    content: "";
  }

  /* As the number on To check, which it opens. */
  .to-check span {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 0.25rem;
    padding: 0 0.5rem;
    border-radius: 999px;
    background: var(--select);
    color: var(--ink);
    font-size: 0.8125rem;
    line-height: 1.5rem;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .to-check b {
    font-weight: 600;
  }

  .to-check :global(.icon) {
    width: 0.75rem;
    height: 0.75rem;
    margin-inline-end: -0.125rem;
    color: var(--muted);
  }

  .to-check:hover span {
    box-shadow: inset 0 0 0 1px var(--line);
  }

  /* With the count under the name, the rest of the row lines up with the name. */
  .asking {
    --line-height: 2.75rem;
  }

  .asking > .cell:not(.name) {
    align-self: start;
    min-height: var(--line-height);
  }

  .asking > .name {
    align-items: start;
  }

  /* Where the count goes under most names, it is nearer its own than the next. */
  @container (max-width: 62rem) {
    :global(.app.wide) .asking > .name {
      padding-block-end: 0.5rem;
    }
  }

  .asking > .name :global(:is(label, [data-open-deck])) {
    min-height: var(--line-height);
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

  :global(.app:not(.wide)) :is(.open, .value) {
    min-height: 2.75rem;
  }

  :global(.app.wide) .asking.top {
    --line-height: 3rem;
  }

  /* Under every name, in line with it, and big enough to press. */
  :global(.app:not(.wide)) .titled > :global([data-open-deck]) {
    flex-basis: 100%;
  }

  :global(.app:not(.wide)) .to-check {
    align-items: start;
    min-height: 2.75rem;
  }

  /* Text so large the name has the width to itself: so has the count. */
  @container (max-width: 14rem) {
    :global(.app:not(.wide)) .to-check {
      flex-shrink: 1;
    }

    .to-check span {
      display: block;
      flex-shrink: 1;
      border-radius: 0.75rem;
      white-space: normal;
    }

    .to-check :global(.icon) {
      display: none;
    }
  }

  :global(.app:not(.wide)) .collection .value > :global(.icon) {
    display: none;
  }
</style>
