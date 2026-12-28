<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The heading over a collection's decks (decision 175): an arrow that
     folds them away, a folder, its name, which opens its page, and what it
     holds, which stays said while it is folded. While decks are being
     chosen, a tick for all of them. -->
<script lang="ts">
  import type { Tick } from "../core/api";
  import { ticked } from "../list/ticked";
  import Icon from "../nav/Icon.svelte";

  interface Props {
    /** The heading's id, for its section to be named by. */
    id: string;
    name: string;
    status: string;
    /** False for the decks outside every collection, which have no folder. */
    folder: boolean;
    folded: boolean;
    onfold: () => void;
    onopen: (from: HTMLElement) => void;
    /** How many of its decks are chosen, while they are being. */
    chosen?: Tick | null;
    onchoose?: (on: boolean) => void;
  }

  const { id, name, status, folder, folded, onfold, onopen, chosen = null, onchoose }: Props = $props();
</script>

<div class="head" data-section-head>
  <button class="fold" data-fold aria-expanded={!folded} aria-label="{name}: decks" onclick={onfold}><Icon name="chevron" /></button>
  {#if chosen !== null}
    <label class="all"><input use:ticked={{ tick: chosen, waiting: false }} class="tick-box" type="checkbox" aria-label="Every deck in {name}" data-choose-all={id} onchange={(e) => onchoose?.(e.currentTarget.checked)} /></label>
  {/if}
  <h3 {id}>
    <button class="open" data-open-collection={id} aria-label={name} onclick={(e) => onopen(e.currentTarget)}>{#if folder}<span class="folder" data-folder><Icon name="folder" /></span>{/if}<span dir="auto">{name}</span></button>
  </h3>
  <span class="status" data-section-status>{status}</span>
</div>

<style>
  .head {
    container-type: inline-size;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem;
    margin: var(--space-part) 0 var(--space-head);
    box-shadow: inset 0 -1px 0 var(--rule);
  }

  button {
    min-height: 2.75rem;
    border: 0;
    background: none;
    cursor: pointer;
  }

  /* Its arrow stands in line with the page's edge, and presses past it. */
  .fold {
    display: grid;
    flex: none;
    place-content: center;
    width: 2.25rem;
    margin-left: -0.625rem;
    padding: 0;
    color: var(--muted);
  }

  .fold:hover {
    color: var(--ink);
  }

  .fold :global(.icon) {
    width: 1rem;
    height: 1rem;
    stroke-width: 2.2;
  }

  .fold[aria-expanded="true"] :global(.icon) {
    transform: rotate(90deg);
  }

  .all {
    display: grid;
    flex: none;
    place-content: center;
    width: 2.25rem;
    min-height: 2.75rem;
    cursor: pointer;
  }

  /* Never narrower than its longest word, so what it holds takes a line of
     its own before a word is broken. */
  h3 {
    flex: 1 1 0;
    min-width: min-content;
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
  }

  .open {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    /* A word too long for any line is broken, with room for the arrow and the tick. */
    max-width: calc(100cqw - 4.5rem);
    padding: 0.25rem 0;
    font-weight: inherit;
    text-align: start;
    overflow-wrap: break-word;
  }

  .open:hover span[dir] {
    text-decoration: underline;
    text-decoration-thickness: 1px;
    text-underline-offset: 3px;
  }

  .open > span[dir] {
    min-width: 0;
  }

  .folder {
    display: flex;
    color: var(--muted);
  }

  .status {
    flex: none;
    max-width: 100%;
    margin-inline-start: auto;
    padding-block: 0.375rem;
    color: var(--muted);
    font-size: 0.84375rem;
    text-align: end;
  }
</style>
