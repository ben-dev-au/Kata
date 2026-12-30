<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The kind of card a row's cards come in as, and the way to the fields of
     their types in the file. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import { kindOf } from "../editor/draft";
  import Icon from "../nav/Icon.svelte";
  import { rowAt, set, setAbove, setOn } from "./choices";
  import type { ImportFlow } from "./flow.svelte";
  import Follow from "./Follow.svelte";
  import type { OpenMenu } from "./menu";
  import Option from "./Option.svelte";
  import { typesShown } from "./view.svelte";
  import { IMPORT_KINDS } from "./words";

  interface Props {
    flow: ImportFlow;
    plan: ImportPlan;
    menu: OpenMenu;
    done: () => void;
    ontype: (id: string) => void;
  }

  const { flow, plan, menu, done, ontype }: Props = $props();
  const row = $derived(menu.card === null ? rowAt(plan.rows, menu.ref.path) : undefined);
  const now = $derived(menu.card?.kind ?? row?.kind.value ?? null);
  const asked = $derived(setOn(flow.choices, menu.ref).kind ?? setAbove(flow.choices, menu.ref, "kind")?.value);
  const types = $derived(typesShown(plan).filter((t) => t.id === menu.card?.type || row?.types.some(({ id }) => id === t.id)));
</script>

{#if now === "picture"}
  <p class="note">Picture cards can't change type.</p>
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
  <p class="group">Its fields</p>
  {#each types as type (type.id)}
    <Option name="type-{type.id}" words={type.name} onpick={() => ontype(type.id)}>
      {#snippet note()}{#if type.lacks !== null}<small>To check</small>{/if}<Icon name="chevron" />{/snippet}
    </Option>
  {/each}
{/if}

<style>
  small {
    flex: none;
    font-size: 0.8125rem;
    font-weight: 700;
  }
</style>
