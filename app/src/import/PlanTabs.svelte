<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The plan's views: its decks, the file's types, and the cards to check,
     where the file has them. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import Count from "./Count.svelte";
  import { typesShown, type ImportView, type Tab } from "./view.svelte";

  const { plan, view, typesWords }: { plan: ImportPlan; view: ImportView; typesWords: string } = $props();
  const asks = $derived(plan.checks.reduce((sum, g) => sum + g.asks, 0));
  const tabs = $derived<{ id: Tab; words: string }[]>([
    { id: "decks", words: "Decks" },
    ...(typesShown(plan).length > 0 ? [{ id: "types" as const, words: typesWords }] : []),
    ...(view.hadChecks ? [{ id: "check" as const, words: "To check" }] : []),
  ]);
</script>

{#if tabs.length > 1}
  <div class="tabs" role="group" aria-label="Show" data-plan-tabs>
    {#each tabs as { id, words } (id)}
      <button type="button" aria-pressed={view.tab === id} onclick={() => view.show(id, plan)} data-tab={id}>{words}{#if id === "check"}<Count count={asks} done="all settled" strong />{/if}</button>
    {/each}
  </div>
{/if}

<style>
  .tabs {
    display: inline-flex;
    justify-self: start;
    max-width: 100%;
    padding: 2px;
    border-radius: 1.375rem;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--rule);
  }

  button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    min-height: 2.25rem;
    padding: 0 1.125rem;
    border: 0;
    border-radius: 1.25rem;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  button:hover {
    color: var(--ink);
  }

  [aria-pressed="true"] {
    background: light-dark(var(--surface), var(--select));
    box-shadow: var(--shadow);
    color: var(--ink);
    font-weight: 600;
  }

  :global(.app:not(.wide)) .tabs {
    display: flex;
    flex-wrap: wrap;
    justify-self: stretch;
  }

  :global(.app:not(.wide)) button {
    flex: 1 1 auto;
    min-width: 0;
    min-height: 2.75rem;
    padding: 0 0.5rem;
    white-space: nowrap;
  }
</style>
