<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Every card of one of the file's types, in its decks, with a column for
     each field and where it goes. For looking: pressing a card shows it. -->
<script lang="ts">
  import type { ImportNote, ImportPlan, SourceType } from "../core/api";
  import CardPages from "./CardPages.svelte";
  import DeckName from "./DeckName.svelte";
  import FieldValue from "./FieldValue.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import Frame from "./Frame.svelte";
  import MoreRow from "./MoreRow.svelte";
  import { deckTree, rowsWith, type Deck } from "./tree";
  import type { ImportView } from "./view.svelte";
  import { n, WHERE_WORDS } from "./words";

  interface Props {
    flow: ImportFlow;
    plan: ImportPlan;
    view: ImportView;
    type: SourceType;
    onshow: (note: ImportNote) => void;
  }

  const { flow, plan, view, type, onshow }: Props = $props();
  let table: HTMLElement;
  const open = $derived(view.openOfType);
  const decks = $derived(deckTree(rowsWith(plan.rows, type.id)));
  /** Its fields but the shapes over a picture, which have no words; the first is beside the names. */
  const fields = $derived(type.fields.map((f, at) => ({ ...f, at })).filter((f) => f.at !== type.shapes));
  const first = $derived(fields[0]);
  const others = $derived(fields.slice(1));
  const each = (count: number, width: string) => (count > 0 ? `repeat(${String(count)}, ${width})` : "");
  const wide = $derived({ columns: `minmax(var(--pin), 1.2fr) 3.75rem repeat(${String(Math.max(1, others.length))}, minmax(9.5rem, 1fr))`, least: `calc(var(--pin) + ${String(3.75 + Math.max(1, others.length) * 9.5)}rem)` });
  const phone = $derived({ columns: `var(--name) 3.75rem ${each(others.length - 1, "9.5rem")} var(--last)`, least: `calc(var(--pin) + ${String(3.75 + Math.max(0, others.length - 1) * 9.5)}rem + var(--last))` });
  const countOf = (deck: Deck) => deck.row.types.find((t) => t.id === type.id) ?? { cards: 0, own: 0 };

  function toCard(key: string) {
    table.querySelector<HTMLElement>(`[data-note="${CSS.escape(key)}"] button`)?.focus();
  }
</script>

{#snippet heading(name: string, where: string, out: boolean)}<span class="field" class:out><span dir="auto">{name}</span><small>{where}</small></span>{/snippet}

{#snippet deckRows(deck: Deck)}
  {@const { cards, own } = countOf(deck)}
  <div class="row" class:top={deck.row.path.length === 1} class:deep={deck.row.path.length > 3} role="row" data-type-row={deck.row.path.join("/")}>
    <div class="cell name" role="rowheader" style:--depth={deck.row.path.length - 1}>
      <DeckName {deck} inside={deck.inside.length} open={open.has(deck.id)} ontoggle={() => (open.has(deck.id) ? open.delete(deck.id) : open.add(deck.id))} />
    </div>
    <div class="cell number" role="cell">{n(cards)}</div>
  </div>
  {#if open.has(deck.id)}
    {#each deck.inside as inside (inside.id)}{@render deckRows(inside)}{/each}
    {#if own > 0}
      <CardPages {flow} page={async (from, count) => (await flow.notes({ type: type.id, within: { deck: deck.row.path } }, from, count)).notes} {own} onmore={(note) => toCard(note.key)}>
        {#snippet row(note)}
          <div class="row card" class:now={view.example?.key === note.key} role="row" data-note={note.key}>
            <div class="cell name" role="rowheader" style:--depth={deck.row.path.length}>
              <button type="button" aria-current={view.example?.key === note.key ? "true" : undefined} onclick={() => onshow(note)}><FieldValue field={first === undefined ? undefined : note.fields[first.at]} none="Empty" /></button>
            </div>
            <div class="cell" role="cell"></div>
            {#each others as field (field.at)}<div class="cell value" class:out={field.side === "out"} role="cell"><FieldValue field={note.fields[field.at]} /></div>{/each}
          </div>
        {/snippet}
        {#snippet rest(next, more, failed)}<MoreRow depth={deck.row.path.length} {next} {more} {failed} />{/snippet}
      </CardPages>
    {/if}
  {/if}
{/snippet}

<div bind:this={table}>
  <Frame label="{type.name} cards" {wide} {phone} tall>
    {#snippet head()}
      <div class="cell name" role="columnheader">{#if first}{@render heading(first.name, WHERE_WORDS[first.side], first.side === "out")}{/if}</div>
      <div class="cell number" role="columnheader"><span class="visually-hidden">Cards</span></div>
      {#each others as field (field.at)}<div class="cell" role="columnheader">{@render heading(field.name, WHERE_WORDS[field.side], field.side === "out")}</div>{/each}
    {/snippet}
    {#each decks as deck (deck.id)}{@render deckRows(deck)}{/each}
  </Frame>
</div>

<style>
  .field {
    display: grid;
    min-width: 0;
    line-height: 1.3;
  }

  .field > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  small {
    color: var(--muted);
    font-size: 0.875rem;
    font-weight: 400;
  }

  .out {
    color: var(--muted);
  }

  button {
    display: flex;
    flex: 1;
    align-items: center;
    min-width: 0;
    min-height: 2.25rem;
    padding: 0;
    border: 0;
    background: none;
    text-align: start;
    cursor: pointer;
  }

  .now button {
    font-weight: 600;
  }

  .value {
    padding-inline: 0.625rem;
    font-size: 0.875rem;
  }

  :global(.app:not(.wide)) button {
    min-height: 2.75rem;
  }
</style>
