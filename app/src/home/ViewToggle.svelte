<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Decks as piles or as a table (decision 113), kept on this device. On a
     phone the icons say it; the words stay for screen readers. -->
<script lang="ts">
  import type { Layout } from "./view.svelte";

  interface Props {
    layout: Layout;
    onchange: (layout: Layout) => void;
  }

  const { layout, onchange }: Props = $props();
</script>

<div class="seg" role="group" aria-label="Show decks as">
  <button data-layout="stacks" aria-pressed={layout === "stacks"} onclick={() => onchange("stacks")}>
    <svg viewBox="0 0 14 14" aria-hidden="true"><rect x="2" y="2" width="10" height="5" rx="1.2" /><path d="M3 9.5h8M4 12h6" /></svg><span class="word">Stacks</span>
  </button>
  <button data-layout="table" aria-pressed={layout === "table"} onclick={() => onchange("table")}>
    <svg viewBox="0 0 14 14" aria-hidden="true"><path d="M2 3h10M2 7h10M2 11h10" /></svg><span class="word">Table</span>
  </button>
</div>

<style>
  /* Raised, as the sort bar beside it is, with the chosen half shaded (decision 164). */
  .seg {
    display: inline-flex;
    flex: none;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: 0.8125rem;
  }

  button {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    min-height: 2.125rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: 999px 0 0 999px;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }

  button:last-child {
    border-radius: 0 999px 999px 0;
  }

  /* A taller target than it looks. */
  button::after {
    content: "";
    position: absolute;
    inset: -0.3125rem 0;
  }

  button[aria-pressed="true"] {
    background: var(--select);
    box-shadow: inset 0 0 0 1px var(--rule);
    color: var(--ink);
    font-weight: 500;
  }

  svg {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .word {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  button:hover {
    color: var(--ink);
  }

  :global(.wide) .word {
    position: static;
    width: auto;
    height: auto;
    overflow: visible;
    clip-path: none;
  }
</style>
