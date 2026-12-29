<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One card that lacks something: what it has, what could stand in, and
     whether it is kept, by itself or with every other like it. -->
<script lang="ts">
  import { untrack } from "svelte";
  import type { ImportNote, SettleChoice, SourceType, WithChoice } from "../core/api";
  import CardFace from "./CardFace.svelte";
  import type { Listed } from "./checks.svelte";
  import FieldValue from "./FieldValue.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import Section from "./Section.svelte";
  import { kept, sideOf } from "./settle";
  import { draftId, type Draft } from "./view.svelte";
  import { n, SIDE_WORDS } from "./words";

  interface Props {
    flow: ImportFlow;
    note: ImportNote;
    list: Listed;
    /** Its type in the file; none for text. */
    type: SourceType | undefined;
    typeWords: string;
    /** The names of its fields. */
    names: readonly string[];
    /** What is said of this card by itself. */
    own: SettleChoice | undefined;
    /** What was picked or typed for cards since looked away from. */
    drafts: Map<string, Draft>;
    /** What is shown is from before the last choice. */
    behind: boolean;
    onsettle: (settle: SettleChoice, all: boolean) => void;
    onundo: (all: boolean) => void;
  }

  const { flow, note, list, type, typeWords, names, own, drafts, behind, onsettle, onundo }: Props = $props();
  const id = $props.id();
  /** The field chosen by its place, or words of one's own. */
  const { why, stands, together } = $derived(note.check ?? { why: list.group.why, stands: "asks" as const, together: false });
  const draft = untrack(() => draftId(note.key, why));
  const begun = untrack(() => drafts.get(draft));
  let picked = $state<number | "own" | null>(begun?.picked ?? null);
  let typed = $state(begun?.typed ?? "");
  $effect(() => {
    if (picked !== null) drafts.set(draft, { picked, typed });
  });

  const side = $derived(sideOf(why));
  const word = $derived(side === null ? "" : SIDE_WORDS[side].toLowerCase());
  /** The side it doesn't lack now, and what that was given if it lacked it too: for this card, or with the others. */
  const other = $derived(side === null ? null : side === "front" ? "back" : "front");
  const mine = $derived(typeof own === "object" && other !== null ? own.keep[other] : undefined);
  const theirs = $derived(other === null || showing(other).length > 0 ? undefined : flow.choices.groups.flatMap(({ type: of, settle }) => (of === list.group.type && typeof settle === "object" ? [settle.keep[other]] : [])).find((it) => it !== undefined));
  const before = $derived(mine ?? theirs);
  /** Fields with something in them that no side but Extra shows. */
  const free = $derived(note.fields.map((field, at) => ({ field, at })).filter(({ field, at }) => field.holds && !(before !== undefined && "field" in before && before.field === at) && (note.sides[at] === "out" || note.sides[at] === "extra")));
  const isOwn = $derived(picked === "own" || free.length === 0);
  const given = $derived<WithChoice | null>(isOwn ? (typed.trim() === "" ? null : { words: typed.trim() }) : typeof picked === "number" ? { field: picked } : null);
  const isReady = $derived(side === null || given !== null);
  const isField = $derived(given !== null && "field" in given);
  const title = $derived(stands === "kept" ? "Kept" : stands === "left" ? "Left out" : side === null ? "Whole picture shows" : `${free.length > 0 ? "Choose" : "Write"} the ${word}`);
  /** Those the field chosen would keep: one with nothing in it stays to check. */
  const holds = $derived(typeof picked === "number" ? (list.holding[picked] ?? 0) : list.group.asks);
  function showing(at: "front" | "back") {
    return note.fields.filter((field, i) => note.sides[i] === at && (field.holds || field.picture !== null));
  }
</script>

{#snippet half(at: "front" | "back")}
  <div class="half">
    <h4 id="{id}-{at}">{SIDE_WORDS[at]}</h4>
    {#if at !== side}
      {#if before !== undefined && "words" in before}<p dir="auto">{before.words}</p>{:else}{#each before === undefined ? showing(at) : note.fields.slice(before.field, before.field + 1) as field, i (i)}<p><FieldValue {field} whole /></p>{/each}{/if}
      {#if mine !== undefined}<button type="button" class="link" disabled={behind} onclick={() => onundo(false)} data-change>Change</button>{/if}
    {:else if free.length > 0}
      <div class="ways" role="radiogroup" aria-label="Choose the {word}">
        {#each free as { field, at: place } (place)}
          <label data-use={place}>
            <input type="radio" name="{id}-use" value={place} bind:group={picked} />
            <b dir="auto">{names[place] ?? ""}</b>
            <span class="value"><FieldValue {field} whole /></span>
          </label>
        {/each}
        <label>
          <input type="radio" name="{id}-use" value="own" bind:group={picked} aria-label="Write your own" />
          {@render write("Write your own")}
        </label>
      </div>
    {:else}{@render write("")}{/if}
  </div>
{/snippet}

{#snippet write(placeholder: string)}<textarea rows="1" bind:value={typed} oninput={() => (picked = "own")} {placeholder} aria-label="Write the {word}" dir="auto" data-own-words></textarea>{/snippet}

<Section {title} name="check-card">
  <div class="body" data-check-note={note.key} data-stands={stands}>
    {#if stands === "asks" && side !== null}
      <div>{@render half("front")}{@render half("back")}</div>
    {:else}
      {#if stands === "asks"}<p class="says">Kata can't tell which parts {typeWords.split(" ")[0]} hid.</p>{/if}
      <CardFace {flow} path={note.path} card={note.key} />
    {/if}
    <div class="acts">
      <span>This card</span>
      {#if stands === "asks"}
        <button type="button" class="btn main" disabled={!isReady || behind} onclick={() => onsettle(kept(why, given), false)} data-keep>Keep</button>
        <button type="button" class="link" disabled={behind} onclick={() => onsettle("out", false)} data-leave>Leave out</button>
        {#if list.group.asks > 1}
          <span>All {n(list.group.asks)}</span>
          <button type="button" class="btn" disabled={(side !== null && !isField) || holds === 0 || behind} onclick={() => onsettle(kept(why, given), true)} data-keep-all>{typeof picked === "number" ? `Use ${names[picked] ?? ""}${holds < list.group.asks ? ` (${n(holds)})` : ""}` : "Keep"}</button>
          <button type="button" class="link" disabled={behind} onclick={() => onsettle("out", true)} data-leave-all>Leave out</button>
        {/if}
      {:else}
        <button type="button" class="btn" disabled={behind} onclick={() => onundo(false)} data-undo-one>Undo</button>
        {#if together}
          <span>All {n(list.group.together)}</span>
          <button type="button" class="btn" disabled={behind} onclick={() => onundo(true)} data-undo-all>Undo</button>
        {/if}
      {/if}
    </div>
    <dl>
      <div><dt>Deck</dt><dd dir="auto">{note.path.join(" › ")}</dd></div>
      {#if type}<div><dt>{typeWords}</dt><dd dir="auto">{type.name}</dd></div>{/if}
      {#if note.tags.length > 0}<div><dt>Tags</dt><dd dir="auto">{note.tags.map((t) => t.name).join(", ")}</dd></div>{/if}
    </dl>
  </div>
</Section>

<style>
  .body {
    display: grid;
    gap: 1rem;
    padding: 1rem;
    container-type: inline-size;
  }

  .half {
    display: grid;
    gap: 0.375rem;
    padding-block: 0.25rem 1rem;
  }

  .half + .half {
    padding-block: 1rem 0;
    border-top: 1px solid var(--line);
  }

  h4 {
    margin: 0;
    font-size: 1.0625rem;
    font-weight: 700;
  }

  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .says {
    line-height: 1.5;
  }

  .ways {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
  }

  label {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: center;
    gap: 0.75rem;
    min-height: 2.75rem;
    cursor: pointer;
  }

  label + label {
    border-top: 1px solid var(--rule);
  }

  label b {
    max-width: 10rem;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  /* A long field is read by its start: the rest scrolls. */
  .value {
    max-height: 9rem;
    padding-block: 0.375rem;
    overflow-y: auto;
  }

  input {
    width: 1.125rem;
    height: 1.125rem;
    margin: 0;
    accent-color: var(--action);
  }

  textarea {
    width: 100%;
    min-height: 2.5rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
    field-sizing: content;
    resize: vertical;
  }

  label textarea {
    grid-column: 2 / -1;
    margin-block: 0.375rem;
  }

  .acts {
    display: grid;
    grid-template-columns: auto minmax(9rem, auto) auto 1fr;
    align-items: center;
    gap: 0.75rem;
    padding-top: 1rem;
    border-top: 1px solid var(--line);
  }

  .acts span {
    grid-column: 1;
    margin-inline-end: 0.5rem;
    font-weight: 600;
  }

  .btn {
    min-height: 2.75rem;
    max-width: 15rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
    overflow: hidden;
    cursor: pointer;
  }

  .main {
    background: var(--action);
    box-shadow: none;
    color: var(--action-ink);
  }

  .btn:disabled {
    background: var(--sunk);
    box-shadow: none;
    color: var(--muted);
    font-weight: 500;
    cursor: default;
  }

  .link {
    justify-self: start;
    min-height: 2.75rem;
    padding: 0 0.75rem;
    border: 0;
    background: none;
    font-weight: 500;
    text-decoration: underline;
    text-underline-offset: 0.15em;
    white-space: nowrap;
    cursor: pointer;
  }

  :global(.app:not(.wide)) .acts {
    grid-template-columns: auto minmax(0, 1fr) auto;
  }

  :global(.app:not(.wide)) .acts span {
    margin: 0;
  }

  /* No room for all of it on a line: what it is for goes over it. */
  @container (max-width: 19rem) {
    :global(.app) .body .acts {
      grid-template-columns: minmax(0, auto) auto 1fr;
      gap: 0.25rem 0.75rem;
    }

    :global(.app) .body .acts span {
      grid-column: 1 / -1;
    }

    :global(.app) .body .acts span:not(:first-child) {
      margin-top: 0.5rem;
    }

    .acts .btn {
      padding-block: 0.375rem;
      white-space: normal;
      overflow-wrap: anywhere;
    }
  }

  dl {
    display: grid;
    gap: 0.25rem;
    margin: 0;
    padding-top: 1rem;
    border-top: 1px solid var(--rule);
    color: var(--muted);
    font-size: 0.9375rem;
  }

  dl div {
    display: grid;
    grid-template-columns: 5.5rem minmax(0, 1fr);
  }

  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }

  /* 16px or more: the phone zooms the page into a smaller field. */
  :global(.app:not(.wide)) textarea {
    min-height: 2.75rem;
    font-size: max(1rem, 16px);
  }
</style>
