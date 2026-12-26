<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Boxes to tick, one to a line. A long list gets a field to find one by
     name, and is drawn a hundred lines at a time. -->
<script lang="ts" module>
  export interface TickLine {
    readonly id: string;
    readonly name: string;
    /** How far in it stands: a deck inside another. */
    readonly depth?: number;
  }

  /** More lines than this get a field to find one. */
  const FIND_FROM = 12;
  /** Lines drawn at first, and added each time more are asked for. */
  const BATCH = 100;
</script>

<script lang="ts">
  import { flushSync, type Snippet } from "svelte";
  import SearchField from "./SearchField.svelte";
  import { lowerText, sortKey } from "../core/sort-key";

  interface Props {
    lines: readonly TickLine[];
    isOn: (id: string) => boolean;
    ontick: (id: string, on: boolean) => void;
    /** The find field's name: "Find a deck". */
    find: string;
    /** Drawn between a line's box and its name. */
    mark?: Snippet<[string]>;
  }

  const { lines, isOn, ontick, find, mark }: Props = $props();
  let text = $state("");
  const found = $derived.by(() => {
    // Accents and case aside, and Greek's final sigma as any other.
    const key = (name: string) => lowerText(sortKey(name));
    const typed = key(text.trim());
    return typed === "" ? lines : lines.filter((line) => key(line.name).includes(typed));
  });
  let most = $state(BATCH);
  const shown = $derived(found.slice(0, most));
  const next = $derived(Math.min(BATCH, found.length - shown.length));
  let list: HTMLElement;

  function search(typed: string) {
    text = typed;
    most = BATCH;
  }

  /** Draw the next lines, and go on from the first of them: the button may be gone. */
  function showMore() {
    const from = shown.length;
    most += BATCH;
    flushSync();
    list.querySelectorAll<HTMLInputElement>("[data-tick] input")[from]?.focus();
  }
</script>

{#if lines.length > FIND_FROM || text !== ""}
  <div class="find"><SearchField label={find} bind:text={() => text, search} /></div>
{/if}
<div class="lines" bind:this={list}>
  {#each shown as { id, name, depth = 0 } (id)}
    <label class="tick" data-tick={id} style:--in="{(text === '' ? depth : 0) * 1.125}rem">
      <input type="checkbox" checked={isOn(id)} onchange={(e) => ontick(id, e.currentTarget.checked)} />
      {@render mark?.(id)}
      <span class="name" dir="auto">{name}</span>
    </label>
  {/each}
  {#if shown.length === 0}
    <p class="note">None match.</p>
  {:else if shown.length < found.length}
    <button class="more" data-show-more onclick={showMore}>Show {next} more</button>
  {/if}
</div>

<style>
  .find {
    display: flex;
    padding: 0.25rem 0.375rem 0.375rem;
  }

  .lines {
    display: grid;
    max-height: 18rem;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .tick {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-width: 0;
    min-height: 2.375rem;
    padding: 0 0.75rem;
    padding-inline-start: calc(0.75rem + var(--in));
    border-radius: calc(var(--radius) - 2px);
    font-size: 0.875rem;
    cursor: pointer;
  }

  .tick:hover {
    background: var(--select);
  }

  /* A finger's height on a touch screen. */
  :global(.app:not(.wide)) .tick {
    min-height: 2.75rem;
  }

  input {
    display: grid;
    flex: none;
    place-content: center;
    width: 1.125rem;
    height: 1.125rem;
    margin: 0;
    border-radius: 4px;
    box-shadow: inset 0 0 0 1.5px var(--line);
    appearance: none;
    cursor: pointer;
  }

  input:checked {
    background: var(--action);
    box-shadow: none;
  }

  input:checked::after {
    content: "";
    width: 0.3125rem;
    height: 0.5625rem;
    margin-bottom: 0.125rem;
    border: solid var(--action-ink);
    border-width: 0 2px 2px 0;
    transform: rotate(45deg);
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .more {
    min-height: 2.375rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: calc(var(--radius) - 2px);
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.875rem;
    font-weight: 600;
    text-align: start;
    cursor: pointer;
  }

  .more:hover {
    background: var(--select);
  }

  :global(.app:not(.wide)) .more {
    min-height: 2.75rem;
  }

  .note {
    margin: 0;
    padding: 0.5rem 0.75rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }
</style>
