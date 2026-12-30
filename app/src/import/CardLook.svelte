<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How one card will look, opened under its row. -->
<script lang="ts">
  import CardFace from "./CardFace.svelte";
  import type { ImportFlow } from "./flow.svelte";

  const { flow, path, card, onclose }: { flow: ImportFlow; path: readonly string[]; card: string; onclose: () => void } = $props();
</script>

<div class="look" data-card-look>
  <div class="head">
    <span tabindex="-1" data-look-title>How this card will look</span>
    <button type="button" onclick={onclose}>Close</button>
  </div>
  <CardFace {flow} {path} {card} />
</div>

<style>
  .look {
    width: min(100%, 40rem);
    padding: 0.25rem 1rem 1.25rem 3.25rem;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .head button {
    min-height: 2.25rem;
    padding: 0 0.25rem;
    border: 0;
    background: none;
    color: var(--ink);
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }

  :global(.app:not(.wide)) .look {
    padding-inline: 0.75rem;
  }

  :global(.app:not(.wide)) .head button {
    min-height: 2.75rem;
  }
</style>
