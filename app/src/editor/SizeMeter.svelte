<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How full a field is, once it nears the 256 KB limit (decision 11). -->
<script lang="ts">
  import { MAX_FIELD_BYTES } from "../core/api";
  import { meterShows, sizeWords } from "./size";

  const { bytes }: { bytes: number } = $props();
  const full = $derived(Math.min(1, bytes / MAX_FIELD_BYTES));
</script>

{#if meterShows(bytes)}
  <p class="meter" data-size-meter>
    <span class="bar" aria-hidden="true"><i style:width="{(full * 100).toFixed(1)}%"></i></span>
    <span>{sizeWords(bytes)}</span>
  </p>
{/if}

<style>
  .meter {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
  }

  .bar {
    flex: none;
    width: 4rem;
    height: 0.25rem;
    border-radius: 999px;
    background: var(--sunk);
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
    background: var(--learn);
  }
</style>
