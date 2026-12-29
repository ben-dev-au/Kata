<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The sheets under a deck: plain shapes moved by transforms. What holds
     them is a size container, for their turns to be read against. -->
<script lang="ts">
  import { turned, type Stack } from "./stack";

  const { stack }: { stack: Stack } = $props();
</script>

{#each stack.sheets as sheet, i (i)}
  <span class="sheet" data-sheet aria-hidden="true" style:transform="translate({sheet.x.toFixed(1)}px, {sheet.y.toFixed(1)}px) {turned(sheet.lift)}"></span>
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
