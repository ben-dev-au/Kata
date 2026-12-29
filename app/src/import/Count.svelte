<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How many, beside a heading or on a tab; a tick once there are none left
     to do. -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";
  import { n } from "./words";

  const { count, done = "", strong = false }: { count: number; /** What none left means, read out: a tick shows for it. */ done?: string; strong?: boolean } = $props();
</script>

<b class:strong data-count-of>{#if count === 0 && done !== ""}<Icon name="tick" /><span class="visually-hidden">{done}</span>{:else}{n(count)}{/if}</b>

<style>
  b {
    display: inline-grid;
    flex: none;
    place-content: center;
    min-width: 1.5rem;
    min-height: 1.5rem;
    padding: 0 0.4375rem;
    border-radius: 999px;
    background: var(--select);
    color: var(--ink);
    font-size: 0.875rem;
    font-weight: 600;
    line-height: 1.5rem;
    font-variant-numeric: tabular-nums;
  }

  .strong {
    background: var(--ink);
    color: var(--surface);
  }

  b :global(.icon) {
    width: 0.875rem;
    height: 0.875rem;
    color: var(--done);
  }

  .strong :global(.icon) {
    color: inherit;
  }
</style>
