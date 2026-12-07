<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The sheets under a deck: plain shapes moved by transforms. -->
<script lang="ts">
  import type { Stack } from "./stack";

  const { stack }: { stack: Stack } = $props();
</script>

{#each stack.sheets as sheet, i (i)}
  <span class="sheet" data-sheet aria-hidden="true" style:transform="translate({sheet.x.toFixed(1)}px, {sheet.y.toFixed(1)}px) rotate({sheet.turn.toFixed(2)}deg)"></span>
{/each}

<style>
  .sheet {
    position: absolute;
    inset: 0;
    border-radius: var(--radius);
    background: var(--soft);
    box-shadow: var(--shadow);
  }
</style>
