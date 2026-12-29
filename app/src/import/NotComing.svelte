<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What in the file can't come in as it is, folded under a count of it. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import Icon from "../nav/Icon.svelte";
  import Count from "./Count.svelte";
  import { notKeptWords, plural, skipWords } from "./words";

  const { plan }: { plan: ImportPlan } = $props();
  const onlyFiles = $derived(plan.skipped.length === 0 && plan.content.removed + plan.content.readAsText === 0);
  const count = $derived(plan.skipped.reduce((sum, s) => sum + s.count, 0) + plan.media.notKept.length + plan.content.removed + plan.content.readAsText);
</script>

{#if count > 0}
  <details data-left-out>
    <summary><span class="caret"><Icon name="chevron" /></span>{onlyFiles ? "Files" : "Things"} that can't come in <Count {count} /></summary>
    <ul>
      {#each plan.skipped as s, i (i)}<li data-skipped={s.why}>{skipWords(s.why, s.count)}</li>{/each}
      {#if plan.content.removed > 0}<li>{plural(plan.content.removed, "card")} with a video, web page or script: the rest of the card comes in without it.</li>{/if}
      {#if plan.content.readAsText > 0}<li>{plural(plan.content.readAsText, "field")} too tangled to convert, kept as plain text.</li>{/if}
      {#each plan.media.notKept as item, i (i)}<li><code>{item.name}</code>: {notKeptWords(item)}.</li>{/each}
    </ul>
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

  ul {
    margin: 0;
    padding-inline-start: 2.5rem;
    line-height: 1.7;
    overflow-wrap: anywhere;
  }
</style>
