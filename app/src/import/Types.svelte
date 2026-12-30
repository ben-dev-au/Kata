<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One of the file's own types at a time: what its cards come in as, which
     field fills each side, how one of them will look, and all of them. -->
<script lang="ts">
  import { untrack } from "svelte";
  import type { FieldSide, ImportNote, ImportPlan } from "../core/api";
  import { kindOf } from "../editor/draft";
  import CardFace from "./CardFace.svelte";
  import Count from "./Count.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import { Latest } from "./latest";
  import PickButton from "./PickButton.svelte";
  import Section from "./Section.svelte";
  import Unread from "./Unread.svelte";
  import TypeCards from "./TypeCards.svelte";
  import TypeMenu, { type TypeColumn } from "./TypeMenu.svelte";
  import { firstWith, typesShown, type ImportView } from "./view.svelte";
  import { SIDE_WORDS } from "./words";

  const { flow, plan, view, typeWords }: { flow: ImportFlow; plan: ImportPlan; view: ImportView; typeWords: string } = $props();
  let menu = $state.raw<{ column: TypeColumn; from: HTMLElement } | null>(null);
  let preview = $state<HTMLElement>();
  /** The type whose first card couldn't be read, and how many times in a row. */
  let unread = $state({ type: "", failures: 0 });
  /** Counts each time it's asked to read the first card again. */
  let tries = $state(0);
  const latest = new Latest();
  const types = $derived(typesShown(plan));
  const type = $derived(types.find((t) => t.id === view.type) ?? types[0]);
  const sides = $derived<readonly FieldSide[]>(type?.kind === "cloze" && type.lacks !== "back" && type.fields.every((f) => f.side !== "back") ? ["front", "extra", "tags"] : ["front", "back", "extra", "tags"]);

  // The first of its cards, until another is pressed.
  $effect(() => {
    void tries;
    const id = type?.id;
    if (id === undefined || view.example !== null) return;
    const path = [...untrack(() => firstWith(plan, id)).path];
    latest.run(
      flow.notes({ type: id, within: { deck: path } }, 0, 1),
      ({ notes: [note] }) => {
        unread = { type: "", failures: 0 };
        if (note !== undefined && view.type === id) view.example = { key: note.key, path: note.path };
      },
      () => (unread = { type: id, failures: unread.type === id ? unread.failures + 1 : 1 }),
    );
    return () => latest.cancel();
  });

  /** The names of the fields that fill `side`. */
  function filling(side: FieldSide): string {
    const names = type?.fields.filter((f) => f.side === side).map((f) => f.name) ?? [];
    return names.length > 0 ? names.join(", ") : type?.lacks === side ? "Choose a field" : "Nothing";
  }

  function show(note: ImportNote) {
    view.example = { key: note.key, path: note.path };
    // It may be further up the page, and on a phone is.
    preview?.scrollIntoView({ block: preview.closest(".app.wide") === null ? "start" : "nearest", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  }
</script>

{#if type}
  <PickButton words={type.name} label={typeWords} name="which" large onpress={(from) => (menu = { column: "which", from })} />
  <div class="pair">
    <Section title="Fields" name="fields">
      <div class="line">
        <span>Card type</span>
        {#if type.kind === "picture"}<span class="fixed">Picture</span>{:else}<PickButton words={type.out ? "Left out" : kindOf(type.kind).name} label="Card type" name="kind" onpress={(from) => (menu = { column: "kind", from })} />{/if}
      </div>
      {#if type.kind === "picture"}
        <div class="line"><span>Picture</span><span class="fixed" dir="auto">{type.fields.filter((f, i) => f.side === "picture" && i !== type.shapes).map((f) => f.name).join(", ")}</span></div>
      {/if}
      {#each sides as side (side)}
        <div class="line">
          <span>{SIDE_WORDS[side]}</span>
          <PickButton words={filling(side)} label={SIDE_WORDS[side]} name={side} wanted={type.lacks === side} onpress={(from) => (menu = { column: side, from })} />
        </div>
      {/each}
    </Section>
    <div class="preview" bind:this={preview}>
      <Section title="Preview" name="preview">
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <div class="ground" role="group" aria-label="How a card will look" tabindex="0">{#if view.example}<CardFace {flow} path={view.example.path} card={view.example.key} />{:else if unread.type === type.id}<Unread words="This card couldn't be read." failures={unread.failures} onagain={() => (tries += 1)} />{/if}</div>
      </Section>
    </div>
  </div>
  <Section title="Cards" name="type-cards">
    {#snippet beside()}<Count count={type.notes} />{/snippet}
    {#key type.id}<TypeCards {flow} {plan} {view} {type} onshow={show} />{/key}
  </Section>
  {#if menu}<TypeMenu {flow} {type} {types} {typeWords} source={plan.source} column={menu.column} from={menu.from} onclose={() => (menu = null)} onpick={(id) => view.showType(id, plan)} />{/if}
{/if}

<style>
  .pair {
    display: grid;
    align-items: start;
    grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr);
    gap: 1.5rem;
  }

  .preview {
    display: grid;
    min-width: 0;
    scroll-margin-top: 1rem;
  }

  .ground {
    min-height: 100%;
    max-height: 26rem;
    padding: 1rem;
    overflow-y: auto;
    background: var(--soft);
  }

  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    min-height: 2.875rem;
    padding: 0.1875rem 1rem;
  }

  .line + .line {
    border-top: 1px solid var(--rule);
  }

  .line > span:first-child {
    flex: none;
    font-weight: 500;
  }

  .fixed {
    width: min(15rem, 62%);
    padding-inline: 0.75rem;
    color: var(--muted);
    overflow-wrap: anywhere;
  }

  :global(.app:not(.wide)) .pair {
    grid-template-columns: minmax(0, 1fr);
  }
</style>
