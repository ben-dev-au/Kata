<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck on Home while decks are being chosen (decision 194): its pile, a
     tick, its name and what it holds. Pressing anywhere but the arrow ticks
     it. One inside a chosen deck goes with that, so it has no say. -->
<script lang="ts">
  import type { DeckSummary } from "../core/api";
  import { ticked } from "../list/ticked";
  import { plural } from "../import/words";
  import Icon from "../nav/Icon.svelte";
  import type { Mark } from "./choosing.svelte";
  import Stack from "./Stack.svelte";
  import { roomFor, stackOf } from "./stack";
  import type { Totals } from "./totals";

  interface Props {
    deck: DeckSummary;
    totals: Totals;
    /** The decks inside it. */
    inside: number;
    mark: Mark;
    onchoose: (on: boolean) => void;
    expanded: boolean;
    ontoggle: () => void;
  }

  const { deck, totals, inside, mark, onchoose, expanded, ontoggle }: Props = $props();
  const id = $props.id();
  const stack = $derived(stackOf(deck.id, { due: totals.dueCards, mastered: totals.mastered, total: totals.total }));
  const held = $derived([totals.total > 0 ? plural(totals.total, "card") : "No cards yet", totals.dueCards > 0 ? `${totals.dueCards.toLocaleString("en-AU")} due` : "", inside > 0 ? `${plural(inside, "deck")} inside` : ""].filter((part) => part !== "").join(", "));
</script>

<div class="item" style:margin={roomFor(stack)}>
  <Stack {stack} />
  <div class="card" class:on={mark.tick === "on" && mark.goesWith === null}>
    <label class="row" class:with={mark.goesWith !== null}>
      <input use:ticked={{ tick: mark.tick, waiting: false }} class="tick-box" type="checkbox" aria-disabled={mark.goesWith !== null} onclick={(e) => mark.goesWith !== null && e.preventDefault()} aria-labelledby="{id}-name" aria-describedby="{id}-held" data-choose={deck.id} onchange={(e) => onchoose(e.currentTarget.checked)} />
      <span class="main">
        <span class="name" id="{id}-name" data-name dir="auto">{deck.name}</span>
        <span class="held" id="{id}-held">{mark.goesWith === null ? held : `Goes with ${mark.goesWith}`}</span>
      </span>
    </label>
    {#if inside > 0}
      <button class="expand" data-expand={deck.id} aria-expanded={expanded} aria-label="{deck.name}: {plural(inside, "deck")} inside" onclick={ontoggle}><Icon name="chevron" /></button>
    {/if}
  </div>
</div>

<style>
  .item {
    container-type: inline-size;
    position: relative;
  }

  .card {
    position: relative;
    display: flex;
    min-height: 3.625rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .card.on {
    box-shadow: 0 0 0 2px var(--action);
  }

  .row {
    display: grid;
    flex: 1;
    grid-template-columns: 2.75rem minmax(0, 1fr);
    align-items: center;
    min-width: 0;
    padding: 0.625rem 0.75rem 0.625rem 0;
    cursor: pointer;
  }

  .row.with {
    cursor: default;
  }

  .tick-box {
    justify-self: center;
  }

  .tick-box[aria-disabled="true"] {
    opacity: 0.45;
    cursor: default;
  }

  .main {
    display: grid;
    gap: 0.125rem;
    min-width: 0;
  }

  .name {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    overflow-wrap: anywhere;
    font-weight: 600;
    font-size: 0.96875rem;
    line-height: 1.3;
  }

  .held {
    color: var(--muted);
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
  }

  .expand {
    display: grid;
    flex: none;
    place-content: center;
    width: 2.75rem;
    padding: 0;
    border: 0;
    border-radius: 0 var(--radius) var(--radius) 0;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  .expand:hover {
    color: var(--ink);
  }

  .expand:focus-visible {
    outline-offset: -3px;
  }

  .expand :global(.icon) {
    width: 0.875rem;
    height: 0.875rem;
    stroke-width: 2.2;
  }

  .expand[aria-expanded="true"] :global(.icon) {
    transform: rotate(90deg);
  }
</style>
