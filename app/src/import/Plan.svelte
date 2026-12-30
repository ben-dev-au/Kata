<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The plan: what importing the file would do, before anything is written.
     Changing a choice builds it again. Import writes it, with Stop. -->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { CardRow, ImportPlan } from "../core/api";
  import Again from "./Again.svelte";
  import Check from "./Check.svelte";
  import Columns from "./Columns.svelte";
  import Facts from "./Facts.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import ImportBar from "./ImportBar.svelte";
  import NotComing from "./NotComing.svelte";
  import PlanTabs from "./PlanTabs.svelte";
  import Table from "./Table.svelte";
  import Types from "./Types.svelte";
  import Undone from "./Undone.svelte";
  import { ImportView } from "./view.svelte";

  const { flow, plan }: { flow: ImportFlow; plan: ImportPlan } = $props();
  const view = new ImportView(untrack(() => plan));
  const importing = $derived(flow.stage === "importing");
  /** "Anki type": what the file's own app calls its kinds of note. */
  const typeWords = $derived(`${plan.source} type`);
  /** On a phone, a card open to check has the screen to itself: not while the import runs, which has its progress to show. */
  const isOpen = $derived(!importing && view.tab === "check" && view.isCardOpen);
  let root: HTMLElement;

  $effect(() => {
    if (plan.checks.length > 0) view.hadChecks = true;
  });

  const isPhone = () => root.closest(".app.wide") === null;

  /** Another tab, opened from inside this one: the page starts again at its top. */
  async function turnTo(wanted: string) {
    await tick();
    if (isPhone()) root.closest("[data-page]")?.scrollTo(0, 0);
    root.querySelector<HTMLElement>(wanted)?.focus();
  }

  async function toType(id: string) {
    view.showType(id, plan);
    await turnTo("[data-pick=which]");
  }

  async function toCheck(card: CardRow, path: readonly string[]) {
    if (card.check === null) return;
    view.show("check", plan);
    view.checking = { key: card.key, path, group: { type: card.type, why: card.check.why } };
    view.isCardOpen = true;
    // Its heading takes the focus once it's read.
    view.isWanted = true;
    await tick();
    if (isPhone()) root.closest("[data-page]")?.scrollTo(0, 0);
  }

  async function undo() {
    const { settled } = view;
    if (settled === null) return;
    view.settled = null;
    view.checking = settled.card;
    view.isCardOpen = true;
    // Its heading takes the focus once the cards are read again.
    view.isWanted = true;
    if (await flow.choose(settled.back)) return;
    view.isWanted = false;
    // Still to be undone, unless something else was opened meanwhile.
    if (view.tab === "check" && view.checking === settled.card) view.settled ??= settled;
    await turnTo("[data-section=check-card] h3");
  }
</script>

<div class="plan" class:opened={isOpen} data-card-open={isOpen ? "" : undefined} bind:this={root}>
  <div class="around"><Facts
      {flow}
      {plan}
      onfresh={() => {
        view.settled = null;
        void flow.startFresh();
      }}
    /></div>
  {#if !importing}
    <div class="around choices">
      {#if plan.again}<Again {plan} restore={flow.choices.restore === true} planning={flow.planning} onchoose={(choice) => void flow.again(choice)} onrestore={(on) => void flow.restore(on)} />{/if}
      {#if plan.columns}<Columns columns={plan.columns} onrole={(column, role) => void flow.role(column, role)} />{/if}
      <PlanTabs {plan} {view} typesWords="{typeWords}s" />
    </div>
    {#if view.tab === "types"}
      <Types {flow} {plan} {view} {typeWords} />
    {:else if view.tab === "check"}
      <Check {flow} {plan} {view} {typeWords} />
    {:else}
      {#if plan.rows.length > 1}<Table {flow} {plan} {view} ontype={(id) => void toType(id)} oncheck={(card, path) => void toCheck(card, path)} />{/if}
      <NotComing {plan} />
    {/if}
  {/if}
  {#if flow.problem}<p class="problem" role="alert" data-plan-problem>{flow.problem}</p>{/if}
  {#if view.settled && isOpen}<div class="pill"><Undone words={view.settled.words} onundo={() => void undo()} /></div>{/if}
  <div class="around bar"><ImportBar {flow} {plan} {view} onundo={() => void undo()} /></div>
</div>

<style>
  .plan {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1.5rem;
  }

  .choices {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1rem;
  }

  .choices:empty,
  .pill {
    display: none;
  }

  .problem {
    margin: 0;
    color: var(--danger);
    line-height: 1.45;
  }

  /* Tabbed to, nothing stops under the bar. */
  .plan :global(:is(button, input, summary, textarea)) {
    scroll-margin-block: 1rem 6rem;
  }

  /* The bar sticks to the foot of the page, not of its own box. */
  .bar {
    display: contents;
  }

  /* On a phone a card open to check has the screen to itself. */
  :global(.app:not(.wide)) .opened .around {
    display: none;
  }

  :global(.app:not(.wide)) .pill {
    position: sticky;
    bottom: 0.75rem;
    z-index: 6;
    display: grid;
    justify-self: center;
    max-width: 100%;
    padding: 0 0.5rem 0 1.25rem;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    box-shadow: var(--shadow-raised);
  }
</style>
