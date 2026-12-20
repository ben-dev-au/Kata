<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How far a deck has got: mastered, learning and new, in the bar's three
     colours (decision 132); suspended cards are the hollow rest of it.
     Words for it live with its owner. -->
<script lang="ts">
  interface Props {
    mastered: number;
    learning: number;
    /** Cards never reviewed, none suspended. */
    fresh: number;
    /** Every card, suspended ones included. */
    total: number;
  }

  const { mastered, learning, fresh, total }: Props = $props();
  const suspended = $derived(Math.max(0, total - mastered - learning - fresh));
  const share = (count: number) => `${((100 * count) / Math.max(total, 1)).toFixed(1)}%`;
</script>

<span class="bar" data-bar aria-hidden="true">
  {#if mastered > 0}<i class="m" style:width={share(mastered)}></i>{/if}
  {#if learning > 0}<i class="l" style:width={share(learning)}></i>{/if}
  {#if fresh > 0}<i class="n" style:width={share(fresh)}></i>{/if}
  {#if suspended > 0}<i class="s" style:width={share(suspended)}></i>{/if}
</span>

<style>
  .bar {
    display: flex;
    flex: 1 1 auto;
    gap: 2px;
    width: var(--bar-width, auto);
    max-width: var(--bar-max, 10rem);
    height: var(--bar-height, 0.3125rem);
    border-radius: 999px;
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
  }

  .m {
    background: var(--done);
  }

  .l {
    background: var(--learn);
  }

  .n {
    background: var(--fresh);
  }

  /* Its own pill, whole when it stands alone, and never too thin to see through. */
  .s {
    min-width: 0.375rem;
    border-radius: 999px;
    box-shadow: inset 0 0 0 1px var(--line);
  }
</style>
