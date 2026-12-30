<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What an import wrote: added, updated, reviews, and what wasn't kept.
     A stopped import says how far it got, in whole batches. -->
<script lang="ts">
  import { onMount } from "svelte";
  import type { ImportPlan, ImportSummary } from "../core/api";
  import { NO_COLLECTION } from "../nav/page-names";
  import LeftOff from "./LeftOff.svelte";
  import { finishWords, n, plural } from "./words";

  interface Props {
    summary: ImportSummary;
    plan: ImportPlan | null;
    /** Opens a collection cards went to. */
    onopen: (collection: string, opener: HTMLElement) => void;
    onagain: () => void;
    ondone: () => void;
  }

  const { summary, plan, onopen, onagain, ondone }: Props = $props();
  const id = $props.id();
  const stopped = $derived(summary.stoppedAt !== null);
  let heading: HTMLElement;
  // What had the focus went with the plan: it goes on from here.
  onMount(() => {
    if (document.activeElement === document.body) heading.focus({ preventScroll: true });
  });
</script>

<section class="panel" aria-labelledby="{id}-done" data-import-summary={stopped ? "stopped" : "done"}>
  <h2 id="{id}-done" tabindex="-1" bind:this={heading}>{stopped ? "Stopped" : "Imported"}</h2>
  {#if stopped}
    <p class="lead" data-stopped>
      {n(summary.stoppedAt ?? 0)} of {plural(summary.total, "card")} came in, each one whole. {finishWords(plan?.chosen ?? "update")}
    </p>
  {/if}
  <p class="row"><span>Cards added</span><b data-count="added">{n(summary.added)}</b></p>
  {#if summary.updated > 0}<p class="row"><span>Cards updated</span><b data-count="updated">{n(summary.updated)}</b></p>{/if}
  {#if summary.answers > 0}<p class="row"><span>Reviews</span><b data-count="answers">{n(summary.answers)}</b></p>{/if}
  {#if summary.movedFromFuture > 0}
    <p class="note" data-moved-from-future>
      {plural(summary.movedFromFuture, "answer")} {summary.movedFromFuture === 1 ? "was" : "were"} dated in the future and now count as today's.
    </p>
  {/if}
  {#if summary.nowIn.length > 0}
    <h3>Where they went</h3>
    <ul class="went">
      {#each summary.nowIn as { id: into, name } (into)}
        <li>
          <span dir="auto">{name ?? NO_COLLECTION}</span>
          <button type="button" class="pill" aria-label="Open {name ?? NO_COLLECTION}" onclick={(e) => onopen(into ?? "none", e.currentTarget)} data-open-collection>Open</button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if summary.notKept.length > 0 || summary.skipped.length > 0}
    <h3>Not kept</h3>
    <div data-not-kept><LeftOff skipped={summary.skipped} notKept={summary.notKept} /></div>
  {/if}

  <div class="acts">
    <button type="button" class="btn go" onclick={ondone}>Done</button>
    <button type="button" class="btn" onclick={onagain}>Import another file</button>
  </div>
</section>

<style>
  .panel {
    padding: 1.125rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  h2 {
    margin: 0 0 0.5rem;
    font-size: 1.1875rem;
    font-weight: 700;
  }

  h2:focus {
    outline: none;
  }

  h3 {
    margin: 1rem 0 0.25rem;
    font-size: 0.9375rem;
  }

  .lead {
    margin: 0 0 0.75rem;
    line-height: 1.45;
  }

  .row {
    display: flex;
    justify-content: space-between;
    margin: 0;
    padding: 0.375rem 0;
    border-bottom: 1px solid var(--rule);
  }

  .row b {
    font-variant-numeric: tabular-nums;
  }

  .note {
    margin: 0.5rem 0 0;
    color: var(--muted);
  }

  .went {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .went li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.375rem 0;
    border-bottom: 1px solid var(--rule);
  }

  .went span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 0.625rem;
    margin-top: 1.25rem;
  }

  .btn {
    min-height: 2.75rem;
    padding: 0 1.125rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }

  .go {
    background: var(--action);
    box-shadow: none;
    color: var(--action-ink);
  }
</style>
