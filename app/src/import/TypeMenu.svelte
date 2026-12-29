<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The menus of one of the file's types: which type, what its cards come
     in as, and which fields fill a side. -->
<script lang="ts" module>
  import type { FieldSide } from "../core/api";

  /** `which` picks the type; `kind` what its cards come in as; a side, the fields that fill it. */
  export type TypeColumn = "which" | "kind" | FieldSide;
</script>

<script lang="ts">
  import type { SourceType } from "../core/api";
  import { kindOf } from "../editor/draft";
  import Ticks from "../list/Ticks.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import Option from "./Option.svelte";
  import Pop from "./Pop.svelte";
  import { setTypeKind, toggleField } from "./settle";
  import { IMPORT_KINDS, n, SIDE_WORDS, WHERE_WORDS } from "./words";

  interface Props {
    flow: ImportFlow;
    type: SourceType;
    types: readonly SourceType[];
    /** The words for a type in the file: "Anki type". */
    typeWords: string;
    /** The app the file is from. */
    source: string;
    column: TypeColumn;
    from: HTMLElement;
    onclose: () => void;
    onpick: (id: string) => void;
  }

  const { flow, type, types, typeWords, source, column, from, onclose, onpick }: Props = $props();
  const side = $derived(column === "which" || column === "kind" ? null : column);
  const title = $derived(side !== null ? SIDE_WORDS[side] : column === "kind" ? "Card type" : typeWords);
  /** Every field but a picture card's own, which stay what they are. */
  const lines = $derived(type.fields.map((f, i) => ({ id: String(i), name: f.name, side: f.side })).filter((f) => f.side !== "picture" && f.id !== String(type.shapes)));
  const sideAt = (id: string) => type.fields[Number(id)]?.side ?? "out";
</script>

<Pop {title} sub={column === "which" ? "in this file" : type.name} name="type-{column}" {from} problem={flow.problem} {onclose}>
  {#snippet children(done)}
    {#if side !== null}
      <Ticks {lines} isOn={(id) => sideAt(id) === side} ontick={(id) => void flow.choose((choices) => toggleField(choices, type, Number(id), side))} find="Find a field" waiting={flow.planning}>
        {#snippet note(id)}{#if sideAt(id) !== side && sideAt(id) !== "out"}<small>In {WHERE_WORDS[sideAt(id)]}</small>{/if}{/snippet}
      </Ticks>
      <p class="note">For every {type.name} card in this file.</p>
    {:else if column === "kind"}
      {#each IMPORT_KINDS as kind (kind)}
        <Option
          name={kind}
          words={kindOf(kind).name}
          on={!type.out && type.kind === kind}
          onpick={() => {
            void flow.choose((choices) => setTypeKind(choices, type.id, kind));
            done();
          }}
        />
      {/each}
      <Option
        name="out"
        words="Leave out"
        apart
        on={type.out}
        onpick={() => {
          void flow.choose((choices) => setTypeKind(choices, type.id, "out"));
          done();
        }}
      />
      {#if flow.choices.types[type.id] !== undefined}
        <Option
          name="usual"
          words="Back to how it was in {source}"
          apart
          onpick={() => {
            void flow.choose((choices) => setTypeKind(choices, type.id, null));
            done();
          }}
        />
      {/if}
      <p class="note">A deck or card set to something else in Decks keeps that.</p>
      {#if type.kind === "cloze" && flow.choices.types[type.id]?.kind === "cloze"}<p class="note">Only a card with a cloze in it can be Cloze. Others keep their own type.</p>{/if}
    {:else}
      {#each types as one (one.id)}
        <Option
          name={one.id}
          words={one.name}
          on={one.id === type.id}
          onpick={() => {
            onpick(one.id);
            done();
          }}
        >
          {#snippet note()}{#if one.lacks !== null}<small class="check">To check</small>{/if}<small>{n(one.notes)}</small>{/snippet}
        </Option>
      {/each}
    {/if}
  {/snippet}
</Pop>

<style>
  small {
    flex: none;
    color: var(--muted);
    font-size: 0.8125rem;
    font-variant-numeric: tabular-nums;
  }

  .check {
    color: var(--ink);
    font-weight: 700;
  }
</style>
