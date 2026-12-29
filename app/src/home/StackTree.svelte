<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Decks as piles, each with the decks inside it folded under it
     (decisions 112 and 113). Expanding a pile sets it straight and slides
     its decks out from under it, each level a little further in; a long
     level shows its first few and a button for the rest. -->
<script lang="ts">
  import { tick } from "svelte";
  import type { MainNumber } from "./card";
  import ChooseCard from "./ChooseCard.svelte";
  import type { Choosing } from "./choosing.svelte";
  import DeckCard from "./DeckCard.svelte";
  import StackTree from "./StackTree.svelte";
  import type { TreeNode } from "./tree";

  interface Props {
    nodes: readonly TreeNode[];
    main: MainNumber;
    now: number;
    /** How deep this level is: 0 at the top. */
    depth?: number;
    isExpanded: (id: string) => boolean;
    ontoggle: (id: string) => void;
    onopen: (id: string, from: HTMLElement) => void;
    /** No sliding, for reduced motion. */
    reduced: boolean;
    /** Decks to show even past their level's first few: one just moved and those above it. */
    revealed?: ReadonlySet<string>;
    /** Decks are being chosen: a press ticks one instead of opening it. */
    choosing?: Choosing | null;
  }

  const { nodes, main, now, depth = 0, isExpanded, ontoggle, onopen, reduced, revealed = new Set(), choosing = null }: Props = $props();
  /** A level shows this many at first. */
  const SHOWN_AT_FIRST = 8;
  /** The indent narrows with depth, so eight levels still fit a phone. */
  const step = (level: number) => Math.max(0.5, 1.25 - 0.25 * (level - 1));
  /** Levels showing everything, by their deck. */
  let more = $state.raw<ReadonlySet<string>>(new Set());
  const n = (count: number) => count.toLocaleString("en-AU");

  /** Show all of `node`'s level, focus on the first deck that wasn't showing. */
  async function showMore(node: TreeNode, event: MouseEvent) {
    const level = (event.currentTarget as HTMLElement).parentElement;
    more = new Set([...more, node.deck.id]);
    await tick();
    const first = node.children[SHOWN_AT_FIRST];
    if (first) level?.querySelector<HTMLElement>(`[data-${choosing ? "choose" : "deck"}="${CSS.escape(first.deck.id)}"]`)?.focus();
  }
</script>

{#each nodes as node (node.deck.id)}
  {@const open = isExpanded(node.deck.id)}
  {@const kids = node.children}
  <div class="group" class:reduced data-node={node.deck.id} data-open={open || undefined}>
    {#if choosing}
      <ChooseCard deck={node.deck} totals={node.totals} inside={kids.length} mark={choosing.mark(node.deck.id)} onchoose={(on) => choosing.choose([node.deck.id], on)} expanded={open} ontoggle={() => ontoggle(node.deck.id)} />
    {:else}<DeckCard
      deck={node.deck}
      totals={node.totals}
      inside={kids.length}
      {main}
      {now}
      expanded={kids.length > 0 ? open : undefined}
      ontoggle={kids.length > 0 ? () => ontoggle(node.deck.id) : undefined}
      onopen={(from) => onopen(node.deck.id, from)}
    />{/if}
    {#if kids.length > 0}
      {@const all = more.has(node.deck.id) || kids.slice(SHOWN_AT_FIRST).some((k) => revealed.has(k.deck.id))}
      {@const shown = all ? kids : kids.slice(0, SHOWN_AT_FIRST)}
      <div class="wrap">
        <div class="kids" role="group" aria-label="Decks in {node.deck.name}" style:--step="{step(depth + 1)}rem" inert={!open}>
          {#if open}
            <StackTree nodes={shown} {main} {now} depth={depth + 1} {isExpanded} {ontoggle} {onopen} {reduced} {revealed} {choosing} />
            {#if kids.length > shown.length}
              <button class="showmore" data-more={node.deck.id} onclick={(event) => showMore(node, event)}>Show {n(kids.length - shown.length)} more in {node.deck.name}</button>
            {/if}
          {/if}
        </div>
      </div>
    {/if}
  </div>
{/each}

<style>
  /* Each pile keeps its own room above and below, not shared with the next. */
  .group {
    display: flow-root;
  }

  .wrap {
    display: grid;
    grid-template-rows: 0fr;
    transition: grid-template-rows 240ms ease;
  }

  .group[data-open] > .wrap {
    grid-template-rows: 1fr;
  }

  .kids {
    min-height: 0;
    overflow: hidden;
    padding-inline-start: var(--step, 1.25rem);
  }

  .group[data-open] > .wrap > .kids {
    padding-top: 0.125rem;
  }

  .reduced > .wrap {
    transition: none;
  }

  .showmore {
    display: block;
    width: 100%;
    min-height: 2.75rem;
    margin: 0 0 0.75rem;
    border: 0;
    border-radius: var(--radius);
    background: none;
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font: inherit;
    font-size: 0.875rem;
    cursor: pointer;
  }

  .showmore:hover {
    color: var(--ink);
  }
</style>
