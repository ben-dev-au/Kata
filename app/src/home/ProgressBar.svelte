<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How far a deck has got: mastered, learning and not yet learnt, in the
     bar's three colours (decision 132). Words for it live with its owner. -->
<script lang="ts">
  interface Props {
    mastered: number;
    learning: number;
    total: number;
  }

  const { mastered, learning, total }: Props = $props();
  const rest = $derived(Math.max(0, total - mastered - learning));
  const share = (count: number) => `${((100 * count) / Math.max(total, 1)).toFixed(1)}%`;
</script>

<span class="bar" data-bar aria-hidden="true">
  {#if mastered > 0}<i class="m" style:width={share(mastered)}></i>{/if}
  {#if learning > 0}<i class="l" style:width={share(learning)}></i>{/if}
  {#if rest > 0}<i class="n" style:width={share(rest)}></i>{/if}
</span>

<style>
  .bar {
    display: flex;
    flex: 1 1 auto;
    gap: 2px;
    width: var(--bar-width, auto);
    max-width: 10rem;
    height: 0.3125rem;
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
</style>
