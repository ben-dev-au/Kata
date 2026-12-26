<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The plan: what importing the file would do, before anything is written.
     Changing a choice builds it again. Import writes it, with Stop. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import Again from "./Again.svelte";
  import Columns from "./Columns.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import NotComing from "./NotComing.svelte";
  import Table from "./Table.svelte";
  import { importLabel, n, restoresWords } from "./words";

  const { flow, plan }: { flow: ImportFlow; plan: ImportPlan } = $props();
  const label = $derived(importLabel(plan));
  const importing = $derived(flow.stage === "importing");
  const run = $derived(flow.run?.state === "running" ? flow.run : null);
  const answers = $derived(plan.again ? plan.again.newAnswers : plan.progress.answers);
  const { suspended } = $derived(plan.progress);
</script>

{#snippet count(name: string, number: number, one: string)}<b data-count={name}>{n(number)}</b> {number === 1 ? one : `${one}s`}{/snippet}

<section class="facts" aria-label="What the file holds" data-plan-summary>
  <div>
    <h2 dir="auto">{plan.file === "" ? "Your text" : plan.file}</h2>
    {#if plan.again}
      <p><b data-count="added">{n(plan.again.added)}</b> new, <b data-count="changed">{n(plan.again.changed)}</b> changed in {plan.source}, <b data-count="same">{n(plan.again.same)}</b> already here as they are.</p>
    {:else}
      <p>
        {@render count("cards", plan.cards, "card")}{#if answers > 0}, {@render count("answers", answers, "review")}{/if}{#if plan.media.images > 0}{answers > 0 ? "," : ""} and {@render count("images", plan.media.images, "image")}{/if} from {plan.source === "Text" ? "text" : plan.source}.
        {#if answers > 0}Your progress comes with them.{/if}
        {#if suspended > 0}{n(suspended)} {suspended === 1 ? "is" : "are"} suspended, as in {plan.source}.{/if}
      </p>
    {/if}
    {#if plan.comesBack.length > 0}<p data-comes-back>{restoresWords(plan.comesBack)}</p>{/if}
    {#if flow.recalled}<p data-recalled>Set as you had it last time.{#if !importing} <button type="button" class="link" onclick={() => void flow.startFresh()}>Start fresh</button>{/if}</p>{/if}
  </div>
  {#if !importing}<button type="button" class="link" onclick={() => void flow.restart()}>Choose another file</button>{/if}
</section>

{#if !importing}
  {#if plan.again}<Again {plan} restore={flow.choices.restore === true} planning={flow.planning} onchoose={(choice) => void flow.again(choice)} onrestore={(on) => void flow.restore(on)} />{/if}
  {#if plan.columns}<Columns columns={plan.columns} onrole={(column, role) => void flow.role(column, role)} />{/if}
  {#if plan.rows.length > 1}<Table {flow} {plan} />{/if}
  <NotComing {plan} />
{/if}

{#if flow.problem}<p class="problem" role="alert" data-plan-problem>{flow.problem}</p>{/if}

{#if !importing}<p class="visually-hidden" role="status">{label ?? "Nothing to import"}</p>{/if}

<div class="foot" data-import-foot>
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
    <span class="calm">Nothing changes until you import.</span>
    <button type="button" class="go" disabled={label === null || flow.planning} onclick={() => void flow.start()} data-import-go>{label ?? "Nothing to import"}</button>
  {/if}
</div>

<style>
  .facts {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    justify-content: space-between;
    gap: 0.5rem 1.5rem;
  }

  h2 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  .facts p {
    margin: 0.125rem 0 0;
    color: var(--muted);
    line-height: 1.45;
  }

  .facts b {
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }

  .link {
    min-height: 2.25rem;
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }

  .problem {
    margin: 0;
    color: var(--danger);
    line-height: 1.45;
  }

  /* Always in reach, however long the table. */
  .foot {
    position: sticky;
    bottom: 0.75rem;
    z-index: 4;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.625rem 0.625rem 0.625rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
    color: var(--muted);
  }

  .foot button {
    min-height: 2.75rem;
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
    color: var(--ink);
  }

  .foot button:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .going {
    flex: 1;
    min-width: 0;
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
    padding: 0.5rem;
  }

  :global(.app:not(.wide)) .going {
    padding-inline-start: 0.75rem;
  }

  :global(.app:not(.wide)) .calm {
    display: none;
  }

  :global(.app:not(.wide)) .go {
    flex: 1;
    min-width: 0;
    white-space: normal;
  }

  :global(.app:not(.wide)) .link {
    min-height: 2.75rem;
  }
</style>
