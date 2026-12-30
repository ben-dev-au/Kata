<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A file with cards already here: the ways in (decision 85), each
     with what it would change. Update is chosen first. -->
<script lang="ts">
  import type { AgainChoice, ImportPlan } from "../core/api";
  import { ticked } from "../list/ticked";
  import { AGAIN_WAYS, againCounts, editedWords, n, plural } from "./words";

  interface Props {
    plan: ImportPlan;
    /** Whether cards deleted here come back. */
    restore: boolean;
    /** A plan is being made again. */
    planning: boolean;
    onchoose: (choice: AgainChoice) => void;
    onrestore: (on: boolean) => void;
  }

  const { plan, restore, planning, onchoose, onrestore }: Props = $props();
  const id = $props.id();
</script>

{#if plan.again}
  {@const again = plan.again}
  {@const edited = editedWords(plan)}
  <section class="panel" aria-labelledby="{id}-again" data-again>
    <h2 id="{id}-again">Cards already here</h2>
    {#if again.newAnswers > 0}
      <p class="note">{plural(again.newAnswers, "review")} done in {plan.source} since {again.newAnswers === 1 ? "comes" : "come"} in too, unless you add new only.</p>
    {/if}
    <div class="ways" role="group" aria-labelledby="{id}-again">
      {#each AGAIN_WAYS as way (way.choice)}
        {@const counts = againCounts(plan, way.choice)}
        <button type="button" class="way" aria-pressed={plan.chosen === way.choice} onclick={() => onchoose(way.choice)} data-way={way.choice}>
          <b>{way.label}</b>
          {#if plan.chosen === way.choice}<span>{way.says(plan)}</span>{/if}
          <small>Adds {n(counts.add)}{#if counts.update > 0}, updates {n(counts.update)}{/if}{#if counts.read > 0}, reads {n(counts.read)} again{/if}</small>
        </button>
      {/each}
    </div>
    {#if edited !== ""}<p class="note" data-edited>{edited}</p>{/if}
    {#if again.deletedInKata > 0}
      <label class="restore" data-restore>
        <input class="tick-box" type="checkbox" use:ticked={{ tick: restore ? "on" : "off", waiting: planning }} onchange={(e) => onrestore(e.currentTarget.checked)} />
        <span>Bring back {plural(again.deletedInKata, "card")} you deleted here</span>
      </label>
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
    align-content: start;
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

  .restore {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.75rem;
    margin-top: 0.375rem;
    cursor: pointer;
  }

  /* Side by side where there's room, so the table isn't pushed far down. */
  :global(.app.wide) .ways {
    grid-template-columns: 1fr 1fr;
  }
</style>
