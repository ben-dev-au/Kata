<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The kind of card a row's cards come in as, and where each field of
     their types goes. Fields are set for the whole file at once. -->
<script lang="ts">
  import type { FieldSide, ImportPlan, SourceType } from "../core/api";
  import { kindOf } from "../editor/draft";
  import Icon from "../nav/Icon.svelte";
  import { rowAt, set, setAbove, setOn } from "./choices";
  import type { ImportFlow } from "./flow.svelte";
  import Follow from "./Follow.svelte";
  import type { OpenMenu } from "./menu";
  import Option from "./Option.svelte";
  import { IMPORT_KINDS, plural, SIDE_WORDS } from "./words";

  const { flow, plan, menu, done }: { flow: ImportFlow; plan: ImportPlan; menu: OpenMenu; done: () => void } = $props();
  /** What a field can be: a picture card's picture and boxes always are that, and no other field is. */
  const SIDES = Object.entries(SIDE_WORDS).filter(([side]) => side !== "picture");
  const row = $derived(menu.card === null ? rowAt(plan.rows, menu.ref.path) : undefined);
  const now = $derived(menu.card?.kind ?? row?.kind.value ?? null);
  const asked = $derived(setOn(flow.choices, menu.ref).kind ?? setAbove(flow.choices, menu.ref, "kind")?.value);
  const types = $derived(plan.types.filter((t) => t.fields.length > 0 && row?.types.includes(t.id)));
</script>

{#snippet fields(type: SourceType)}
  {#each type.fields as field, i (i)}
    {#if field.side === "picture"}
      <p class="field" data-field={field.name}><span dir="auto">{field.name}</span><span>{SIDE_WORDS.picture}</span></p>
    {:else}
      <label class="field">
        <span dir="auto">{field.name}</span>
        <select value={field.side} data-field={field.name} onchange={(e) => void flow.field(type.id, i, e.currentTarget.value as FieldSide)}>
          {#each SIDES as [side, words] (side)}<option value={side}>{words}</option>{/each}
        </select>
      </label>
    {/if}
  {/each}
{/snippet}

{#if now === "picture"}
  <p class="note">A picture card stays one: its boxes ask about its picture.</p>
{:else}
  {#each IMPORT_KINDS as kind (kind)}
    <Option
      name={kind}
      words={kindOf(kind).name}
      on={now === kind}
      onpick={() => {
        void flow.choose((choices) => set(choices, menu.ref, "kind", kind));
        done();
      }}
    />
  {/each}
{/if}
<Follow {flow} row={menu.ref} column="kind" words={(kind) => kindOf(kind).name} otherwise="Back to how it was in {plan.source}" {done} />
{#if now === "cloze" || asked === "cloze"}<p class="note">Only a card with a cloze in it can be Cloze. Others keep their own type.</p>{/if}
{#if types.length > 0}
  <div class="fields">
    <p class="group">Where each field goes</p>
    {#if types.length === 1 && types[0]}
      {@render fields(types[0])}
      <p class="note">For every "{types[0].name}" card in this file.</p>
    {:else}
      {#each types as type (type.id)}
        <details>
          <summary><i class="caret"><Icon name="chevron" /></i><span dir="auto">{type.name}</span><small>{plural(type.notes, "note")}</small></summary>
          {@render fields(type)}
        </details>
      {/each}
      <p class="note">Each is set for every card of its type in this file.</p>
    {/if}
  </div>
{/if}

<style>
  .fields {
    margin-top: 0.375rem;
    padding-top: 0.25rem;
    box-shadow: inset 0 1px 0 var(--rule);
  }

  .field {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 8rem;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.5rem;
    padding: 0 0.625rem;
  }

  p.field {
    margin: 0;
  }

  .field span {
    overflow-wrap: anywhere;
  }

  select {
    min-height: 2rem;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--ink);
    font: inherit;
  }

  summary {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.25rem;
    padding: 0 0.625rem;
    border-radius: 6px;
    cursor: pointer;
  }

  summary::-webkit-details-marker {
    display: none;
  }

  .caret {
    display: inline-flex;
    color: var(--muted);
  }

  .caret :global(.icon) {
    width: 1rem;
    height: 1rem;
  }

  [open] > summary .caret {
    transform: rotate(90deg);
  }

  summary:hover {
    background: var(--select);
  }

  summary span {
    flex: 1;
    overflow-wrap: anywhere;
  }

  small {
    flex: none;
    color: var(--muted);
    font-size: 0.75rem;
  }

  :global(.app:not(.wide)) :is(.field, summary, select) {
    min-height: 2.75rem;
  }
</style>
