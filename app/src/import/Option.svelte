<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One line of a menu in the import's table; the one that holds has a tick. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon, { type IconName } from "../nav/Icon.svelte";

  interface Props {
    words: string;
    icon?: IconName;
    on?: boolean;
    /** Set apart from the lines above it. */
    apart?: boolean;
    name?: string;
    /** Drawn at the line's end. */
    note?: Snippet;
    onpick: () => void;
  }

  const { words, icon, on, apart = false, name, note, onpick }: Props = $props();
</script>

<button type="button" class="option" class:on class:apart aria-pressed={on} data-option={name ?? words} onclick={onpick}>
  {#if icon}<Icon name={icon} />{/if}<span class="words" dir="auto">{words}</span>{@render note?.()}{#if on}<span class="tick"><Icon name="tick" /></span>{/if}
</button>

<style>
  .option {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    width: 100%;
    min-height: 2.25rem;
    padding: 0.25rem 0.625rem;
    border: 0;
    border-radius: 6px;
    background: none;
    font-size: inherit;
    text-align: start;
    cursor: pointer;
  }

  .option:hover {
    background: var(--select);
  }

  .on {
    font-weight: 600;
  }

  .apart {
    margin-top: 0.25rem;
    border-radius: 0 0 6px 6px;
    box-shadow: inset 0 1px 0 var(--rule);
  }

  .words {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .option :global(.icon) {
    width: 1.125rem;
    height: 1.125rem;
    color: var(--muted);
  }

  .tick {
    display: inline-flex;
  }

  .tick :global(.icon) {
    color: var(--ink);
  }

  :global(.app:not(.wide)) .option {
    min-height: 2.75rem;
  }
</style>
