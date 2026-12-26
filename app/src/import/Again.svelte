<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A file with cards already here: the ways in (decision 85), each
     with what it would change. Update is chosen first. -->
<script lang="ts">
  import type { AgainChoice, ImportPlan } from "../core/api";
  import { AGAIN_WAYS, againCounts, n, plural } from "./words";

  const { plan, disabled, onchoose }: { plan: ImportPlan; disabled: boolean; onchoose: (choice: AgainChoice) => void } = $props();
  const id = $props.id();
</script>

{#if plan.again}
  {@const again = plan.again}
  <section class="panel" aria-labelledby="{id}-again" data-again>
    <h2 id="{id}-again">Already here</h2>
    <p class="note">
      {plural(again.same, "card")} {again.same === 1 ? "is" : "are"} already here and {again.same === 1 ? "hasn't" : "haven't"} changed in {plan.source}.
      {#if again.newAnswers > 0}{plural(again.newAnswers, "review")} done in {plan.source} since come in too, unless you add new only.{/if}
    </p>
    <div class="ways" role="group" aria-labelledby="{id}-again">
      {#each AGAIN_WAYS as way (way.choice)}
        {@const counts = againCounts(plan, way.choice)}
        <button type="button" class="way" aria-pressed={plan.chosen === way.choice} {disabled} onclick={() => onchoose(way.choice)} data-way={way.choice}>
          <b>{way.label}</b>
          <span>{way.says(plan)}</span>
          <small>Adds {n(counts.add)}{#if counts.update > 0}, updates {n(counts.update)}{/if}{#if counts.read > 0}, reads {n(counts.read)} again{/if}</small>
        </button>
      {/each}
    </div>
    {#if again.editedInKata > 0}
      <p class="note">{plural(again.editedInKata, "card")} you've edited here also changed in {plan.source}.</p>
    {/if}
    {#if again.deletedInKata > 0}
      <p class="note">{plural(again.deletedInKata, "card")} you deleted here {again.deletedInKata === 1 ? "stays" : "stay"} deleted.</p>
    {/if}
  </section>
{/if}

<style>
  .panel {
    padding: 1.125rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  h2 {
    margin: 0 0 0.5rem;
    font-size: 1.0625rem;
    font-weight: 700;
  }

  .note {
    margin: 0.5rem 0 0;
    color: var(--muted);
    line-height: 1.45;
  }

  .ways {
    display: grid;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }

  .way {
    display: grid;
    gap: 0.125rem;
    padding: 0.75rem 0.875rem;
    border: 0;
    border-radius: calc(var(--radius) / 1.5);
    background: var(--bg);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }

  /* The chosen way: the action's edge, so it reads without colour too. */
  .way[aria-pressed="true"] {
    box-shadow: inset 0 0 0 2px var(--action);
  }

  .way span,
  .way small {
    color: var(--muted);
    line-height: 1.4;
  }

  .way:disabled {
    opacity: 0.6;
    cursor: default;
  }
</style>
