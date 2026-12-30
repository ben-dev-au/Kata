<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Below a deck's cards: how many more there are to show, or that they
     couldn't be read. -->
<script lang="ts">
  import { n } from "./words";

  const { depth, next, more, failed }: { depth: number; next: number; more: () => void; failed: boolean } = $props();
</script>

<div class="row" role="row">
  <div class="cell name" role="cell" style:--depth={depth}>
    {#if failed}<span role="alert">These cards couldn't be read.</span>{:else}<button type="button" onclick={more} data-more-cards>Show {n(next)} more</button>{/if}
  </div>
</div>

<style>
  .name {
    font-size: 0.875rem;
  }

  span {
    color: var(--muted);
  }

  button {
    min-height: 2.25rem;
    padding: 0;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }

  :global(.app:not(.wide)) button {
    min-height: 2.75rem;
  }
</style>
