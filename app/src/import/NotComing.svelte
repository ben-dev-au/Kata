<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What in the file can't come in as it is, folded under a count of it. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import Icon from "../nav/Icon.svelte";
  import Count from "./Count.svelte";
  import LeftOff from "./LeftOff.svelte";

  const { plan }: { plan: ImportPlan } = $props();
  const onlyFiles = $derived(plan.skipped.length === 0 && plan.content.removed + plan.content.readAsText === 0);
  const parts = $derived(
    [
      { words: "Video, web page or script taken out of a card", count: plan.content.removed },
      { words: "Field too tangled to convert, kept as plain text", count: plan.content.readAsText },
    ].filter((part) => part.count > 0),
  );
  const count = $derived(plan.skipped.reduce((sum, s) => sum + s.count, 0) + plan.media.notKept.length + plan.content.removed + plan.content.readAsText);
</script>

{#if count > 0}
  <details data-left-out>
    <summary><span class="caret"><Icon name="chevron" /></span>{onlyFiles ? "Files" : "Things"} that can't come in <Count {count} /></summary>
    <div class="list"><LeftOff skipped={plan.skipped} notKept={plan.media.notKept} {parts} /></div>
  </details>
{/if}

<style>
  details {
    color: var(--muted);
  }

  summary {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.75rem;
    color: var(--ink);
    list-style: none;
    cursor: pointer;
  }

  summary::-webkit-details-marker {
    display: none;
  }

  .caret {
    display: inline-flex;
    color: var(--muted);
  }

  .caret :global(.icon) {
    width: 1rem;
    height: 1rem;
  }

  [open] .caret {
    transform: rotate(90deg);
  }

  .list {
    max-width: 40rem;
    padding-inline-start: 1.375rem;
  }
</style>
