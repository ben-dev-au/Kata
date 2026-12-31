<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck's name in one of the import's tables, which opens what is in it. -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";
  import { fullName, named, type Deck } from "./tree";
  import { n, plural } from "./words";

  const { deck, inside, open, ontoggle }: { deck: Deck; inside: number; open: boolean; ontoggle: () => void } = $props();
</script>

<button type="button" aria-expanded={open} aria-label="{fullName(deck.row)}: {inside > 0 ? `${plural(inside, "deck")} inside` : "its cards"}" data-open-deck onclick={ontoggle}>
  <span class="caret" class:on={open}><Icon name="chevron" /></span><b class:top={deck.row.path.length === 1} dir="auto">{named(deck.row)}</b>
  {#if inside > 0}<small><Icon name="stack" />{n(inside)}</small>{/if}
</button>

<style>
  button {
    display: flex;
    flex: 1 1 auto;
    align-items: center;
    gap: 0.375rem;
    min-width: 0;
    max-width: 100%;
    min-height: 2.25rem;
    padding: 0;
    border: 0;
    background: none;
    text-align: start;
    cursor: pointer;
  }

  b {
    overflow: hidden;
    font-weight: 400;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .top {
    font-weight: 700;
  }

  small {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 0.1875rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  small :global(.icon) {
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

  :global(.off) button {
    color: var(--muted);
  }

  :global(.app:not(.wide)) button {
    min-height: 2.75rem;
  }

  /* Many levels in, or little room for the text's size: the name needs it more than how many decks are inside. */
  :global(.app:not(.wide) .deep) small {
    display: none;
  }

  @container (max-width: 20rem) {
    small {
      display: none;
    }
  }
</style>
