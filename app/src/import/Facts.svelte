<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The file, and what it holds, as figures. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import type { ImportFlow } from "./flow.svelte";
  import { n, restoresWords } from "./words";

  const { flow, plan, onfresh }: { flow: ImportFlow; plan: ImportPlan; onfresh: () => void } = $props();
  const importing = $derived(flow.stage === "importing");
  const total = $derived(plan.rows[0]?.total ?? 0);
  const figures = $derived(
    plan.again
      ? [
          { name: "added", count: plan.again.added, words: "New" },
          { name: "changed", count: plan.again.changed, words: `Changed in ${plan.source}` },
          { name: "same", count: plan.again.same, words: "Already in Kata" },
        ]
      : [
          { name: "cards", count: total, words: "Cards in file" },
          { name: "answers", count: plan.inFile.reviews, words: "Reviews" },
          { name: "images", count: plan.inFile.images, words: "Images" },
          { name: "suspended", count: plan.progress.suspended, words: "Suspended" },
        ].filter((f) => f.name === "cards" || f.count > 0),
  );
</script>

<section aria-label="What the file holds" data-plan-summary>
  <div class="file">
    <h2 dir="auto">{plan.file === "" ? "Your text" : plan.file}</h2>
    {#if !importing}<button type="button" class="link" onclick={() => void flow.restart()}>Choose another file</button>{/if}
  </div>
  <dl>
    {#each figures as { name, count, words } (name)}<div><dt>{words}</dt><dd data-count={name}>{n(count)}</dd></div>{/each}
  </dl>
  {#if plan.comesBack.length > 0}<p data-comes-back>{restoresWords(plan.comesBack)}</p>{/if}
  {#if flow.recalled}<p data-recalled>Set as you had it last time.{#if !importing} <button type="button" class="link" onclick={onfresh}>Start fresh</button>{/if}</p>{/if}
</section>

<style>
  section {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem 2rem;
  }

  .file {
    flex: 1 1 14rem;
    min-width: 0;
  }

  h2 {
    margin: 0;
    font-size: 1.375rem;
    font-weight: 700;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  dl {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 2rem;
    margin: 0;
  }

  /* The figure over what it counts, read out the other way round. */
  dl div {
    display: flex;
    flex-direction: column-reverse;
  }

  dd {
    margin: 0;
    font-size: 1.375rem;
    font-weight: 700;
    line-height: 1.25;
    font-variant-numeric: tabular-nums;
  }

  dt {
    color: var(--muted);
    font-size: 0.9375rem;
  }

  p {
    flex: 1 1 100%;
    margin: 0;
    color: var(--muted);
    line-height: 1.45;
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

  p .link {
    margin-inline-start: 0.375rem;
  }

  :global(.app:not(.wide)) dl {
    flex: 1 1 100%;
    justify-content: space-between;
    gap: 0.5rem 1rem;
  }

  :global(.app:not(.wide)) .link {
    min-height: 2.75rem;
  }
</style>
