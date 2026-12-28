<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Other decks with cards due, peeking in at the edges during review:
     up to four on wide screens, two on phones. Only shapes. -->
<script lang="ts">
  import type { DeckSummary } from "../core/api";
  import Stack from "../home/Stack.svelte";
  import { stackOf } from "../home/stack";

  const { decks }: { decks: readonly DeckSummary[] } = $props();

  const MOST = 4;
  const shown = $derived(decks.filter((d) => d.dueCards > 0).slice(0, MOST));
</script>

<div class="peeks" aria-hidden="true">
  {#each shown as deck (deck.id)}
    <span class="peek">
      <Stack stack={stackOf(deck.id, { due: deck.dueCards, mastered: deck.mastered, total: deck.total })} />
      <span class="top"></span>
    </span>
  {/each}
</div>

<style>
  .peeks {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }

  .peek {
    container-type: inline-size;
    position: absolute;
    width: 9.375rem;
    height: 6rem;
  }

  .top {
    position: absolute;
    inset: 0;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    opacity: 0.9;
  }

  /* Two on a phone: low on the left, high on the right. */
  .peek:nth-child(1) {
    left: -6.5rem;
    top: 30rem;
    transform: rotate(-8deg);
  }

  .peek:nth-child(2) {
    right: -3.75rem;
    top: 9.375rem;
    transform: rotate(7deg);
  }

  .peek:nth-child(n + 3) {
    display: none;
  }

  @media (min-width: 760px) {
    .peek {
      width: 11.875rem;
      height: 7.375rem;
    }

    .peek:nth-child(1) {
      left: -6rem;
      top: 10rem;
      transform: rotate(-7deg);
    }

    .peek:nth-child(2) {
      right: -1rem;
      top: 7.5rem;
      transform: rotate(8deg);
    }

    .peek:nth-child(3) {
      display: block;
      left: -7.5rem;
      top: 29.375rem;
      transform: rotate(5deg);
    }

    .peek:nth-child(4) {
      display: block;
      right: -2.125rem;
      top: 27.5rem;
      transform: rotate(-6deg);
    }
  }
</style>
