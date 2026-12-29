<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What importing now would do, always in reach, and the button that does
     it; then how it is going, with Stop. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import type { ImportFlow } from "./flow.svelte";
  import Undone from "./Undone.svelte";
  import type { ImportView } from "./view.svelte";
  import { importLabel, n, staying } from "./words";

  const { flow, plan, view, onundo }: { flow: ImportFlow; plan: ImportPlan; view: ImportView; onundo: () => void } = $props();
  const importing = $derived(flow.stage === "importing");
  const run = $derived(flow.run?.state === "running" ? flow.run : null);
  const label = $derived(importLabel(plan));
  const none = $derived(plan.rows[0]?.tick === "off" ? "Nothing ticked" : "Nothing to import");
  const stay = $derived(staying(plan));
</script>

{#if !importing}<p class="visually-hidden" role="status">{label ?? none}</p>{/if}

<div class="foot" data-import-foot>
  <div class="inside">
    {#if importing}
      <div class="going">
        <p aria-live="polite" data-import-progress>
          {#if run}{flow.stopping ? `Stopping after this batch… ${n(run.done)} of ${n(run.total)}` : `Adding cards… ${n(run.done)} of ${n(run.total)}`}{:else}Starting…{/if}
        </p>
        <div class="bar" role="progressbar" aria-label="Adding cards" aria-valuemin="0" aria-valuemax={run?.total ?? 0} aria-valuenow={run?.done ?? 0}>
          <i style:transform="scaleX({run === null || run.total === 0 ? 0 : run.done / run.total})"></i>
        </div>
      </div>
      <button type="button" class="stop" disabled={flow.stopping} onclick={() => void flow.stop()} data-import-stop>Stop</button>
    {:else}
      {#if stay.out + stay.here > 0}
        <p class="stay">
          {#if stay.out > 0}<span><b data-staying-out>{n(stay.out)}</b> staying out</span>{/if}
          {#if stay.here > 0}<span><b data-staying-here>{n(stay.here)}</b> already in Kata</span>{/if}
        </p>
      {/if}
      {#if view.settled}<div class="undone"><Undone words={view.settled.words} {onundo} /></div>{/if}
      <button type="button" class="go" disabled={label === null || flow.planning} onclick={() => void flow.start()} data-import-go>{label ?? none}</button>
    {/if}
  </div>
</div>

<style>
  /* Always in reach, however long the table. */
  .foot {
    position: sticky;
    bottom: 0.75rem;
    z-index: 4;
    padding: 0.625rem 0.625rem 0.625rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
    container-type: inline-size;
  }

  .inside {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }

  button {
    min-height: 2.75rem;
    margin-inline-start: auto;
    padding: 0 1.25rem;
    border: 0;
    border-radius: 999px;
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
  }

  .go {
    background: var(--action);
    color: var(--action-ink);
  }

  .stop {
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
  }

  button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .stay {
    display: flex;
    flex-wrap: wrap;
    gap: 0 1.25rem;
    margin: 0;
    color: var(--muted);
  }

  .stay b {
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }

  .undone {
    min-width: 0;
    margin-inline-start: auto;
  }

  .undone + button {
    margin-inline-start: 0;
  }

  .going {
    flex: 1;
    min-width: 0;
    color: var(--muted);
  }

  .going p {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }

  .bar {
    height: 0.375rem;
    margin-top: 0.375rem;
    border-radius: 999px;
    background: var(--sunk);
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
    background: var(--action);
    transform-origin: left;
    transition: transform 0.2s ease-out;
  }

  @media (prefers-reduced-motion: reduce) {
    .bar i {
      transition: none;
    }
  }

  :global(.app:not(.wide)) .foot {
    /* At text so large that it would hide much of the page, it stays at the page's end. */
    bottom: min(0.75rem, (100vw - 19rem) * 100);
    padding: 0.5rem;
  }

  :global(.app:not(.wide)) :is(.going, .stay) {
    padding-inline-start: 0.5rem;
  }

  :global(.app:not(.wide)) .stay {
    flex: 0 1 auto;
    font-size: 0.9375rem;
  }

  :global(.app:not(.wide)) .inside {
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
  }

  :global(.app:not(.wide)) .undone {
    flex: 1 1 100%;
    order: -1;
    margin: 0;
    padding-inline-start: 0.5rem;
  }

  /* No room beside the figures: the button goes under them. */
  @container (max-width: 17rem) {
    :global(.app:not(.wide)) .inside > :is(.stay, .go) {
      flex: 1 1 100%;
    }
  }

  :global(.app:not(.wide)) .go {
    flex: 1 1 auto;
    min-width: 0;
    margin: 0;
    white-space: normal;
  }
</style>
