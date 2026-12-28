<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Where a row's decks go: no collection, a new one, or one already here. -->
<script lang="ts">
  import type { ImportPlan, IntoChoice } from "../core/api";
  import { nameProblem, trimmedName } from "../core/names";
  import { says } from "../names/refusals";
  import { useApp } from "../nav/context";
  import { NO_COLLECTION } from "../nav/page-names";
  import { intoNamed, namedCollections, oneForEach, rowAt, set } from "./choices";
  import type { ImportFlow } from "./flow.svelte";
  import Follow from "./Follow.svelte";
  import type { OpenMenu } from "./menu";
  import Option from "./Option.svelte";

  const { flow, plan, menu, done }: { flow: ImportFlow; plan: ImportPlan; menu: OpenMenu; done: () => void } = $props();
  const { library } = useApp();
  let typed = $state("");
  /** Why the name typed can't be used, until it's changed. */
  let refused = $state("");
  const path = $derived(menu.ref.path);
  const here = $derived(library.collections);
  const now = $derived.by(() => {
    const at = rowAt(plan.rows, path)?.collection.value;
    return at == null ? null : (plan.collections[at] ?? null);
  });
  /** The new ones this import would make, and the deck's own name. */
  const made = $derived([...new Set([...plan.collections.flatMap((c) => (c.id === null && c.name !== null ? [c.name] : [])), ...namedCollections(flow.choices.rows.values())])]);
  const own = $derived(path.at(-1));
  const offersOwn = $derived(own !== undefined && !made.includes(own) && !here.some((c) => c.name === own));
  const tops = $derived(plan.rows.filter((r) => r.path.length === 1).length);

  function pick(into: IntoChoice) {
    void flow.choose((choices) => set(choices, menu.ref, "collection", into));
    done();
  }

  function each() {
    void flow.choose((choices) => oneForEach(choices, plan.rows, here));
    done();
  }

  function name(event: SubmitEvent) {
    event.preventDefault();
    const problem = nameProblem(typed);
    if (problem === null) pick(intoNamed(trimmedName(typed), here));
    else refused = says(problem);
  }

  const nameOf = (into: IntoChoice) => (into === "nowhere" ? NO_COLLECTION : "name" in into ? into.name : (here.find((c) => c.id === into.id)?.name ?? "a collection"));
</script>

<Option name="nowhere" words={NO_COLLECTION} on={now?.name === null} onpick={() => pick("nowhere")} />
{#if made.length > 0 || offersOwn}
  <p class="group">New</p>
  {#each made as name (name)}<Option icon="folder" words={name} on={now?.id === null && now.name === name} onpick={() => pick({ name })} />{/each}
  {#if offersOwn && own !== undefined}<Option icon="plus" words={own} onpick={() => pick({ name: own })} />{/if}
{/if}
{#if here.length > 0}
  <p class="group">Already here</p>
  {#each here as c (c.id)}<Option icon="folder" words={c.name} on={now?.id === c.id} onpick={() => pick({ id: c.id })} />{/each}
{/if}
<form onsubmit={name}>
  <input bind:value={typed} oninput={() => (refused = "")} placeholder="Name a new collection" aria-label="Name a new collection" autocomplete="off" spellcheck="false" dir="auto" />
  <button type="submit">Add</button>
</form>
{#if refused}<p class="problem" role="alert">{refused}</p>{/if}
{#if path.length === 0 && tops > 1}<Option name="each" icon="folder" apart words="One for each top deck" onpick={each} />{/if}
<Follow {flow} row={menu.ref} column="collection" words={nameOf} otherwise="Back to what Kata chose" {done} />
{#if path.length > 1}<p class="note">A deck with its own collection comes out of {path.at(-2)}.</p>{/if}

<style>
  .problem {
    margin: 0 0.625rem 0.375rem;
    color: var(--danger);
    line-height: 1.4;
  }
</style>
