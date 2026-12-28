<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Move a deck (decision 112), or several (decision 194): name a new
     collection for them, or pick the top of one or a deck to go inside;
     everything inside them moves too. Typing finds a deck by name. Says in
     one plain line why a move was refused. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { CoreError, isGone, type CollectionSummary, type DeckSummary } from "../core/api";
  import { trimmedName } from "../core/names";
  import { lowerText } from "../core/sort-key";
  import { moveTargets, type Target } from "../home/move";
  import { plural } from "../import/words";
  import { useApp } from "../nav/context";
  import { nameRefused } from "./refusals";
  import { Saving } from "./saving.svelte";

  interface Props {
    moving: readonly DeckSummary[];
    decks: readonly DeckSummary[];
    collections: readonly CollectionSummary[];
    /** Move them; a refusal rejects with the core's `CoreError`. */
    move: (parent: string | null, collection: string | null) => Promise<void>;
    /** Move them to a new collection of this name. */
    create: (name: string) => Promise<void>;
    /** What to say when a move finds something deleted elsewhere. */
    goneSays?: string;
    /** Gone, moved or not. */
    onclose: () => void;
  }

  const { moving, decks, collections, move, create, goneSays = "That deck has been deleted, perhaps on another device.", onclose }: Props = $props();
  const { library } = useApp();
  let dialog: HTMLDialogElement;
  let query = $state("");
  let named = $state("");
  const saving = new Saving(() => dialog, () => onclose());
  const id = $props.id();
  const targets = $derived(moveTargets(moving, decks, collections, query));

  onMount(() => {
    dialog.showModal();
  });

  const go = (change: () => Promise<void>) =>
    void saving.run(change, (error) => {
      const detail = error instanceof CoreError ? error.detail : null;
      return nameRefused(error) ?? (isGone(error) ? goneSays : detail?.kind === "badInput" ? detail.message : `Kata couldn't move ${moving.length === 1 ? "it" : "them"}. Try again.`);
    });

  function pick(target: Target) {
    if (target.tag === null) go(() => move(target.parent, target.collection));
  }

  /** The one of `all` called that, its capitals aside if none has them the same. */
  const called = <T extends { name: string }>(all: readonly T[], name: string) => all.find((one) => one.name === name) ?? all.find((one) => lowerText(one.name) === lowerText(name));

  /** To the collection called that, if there is one: two of a name would be hard to tell apart. */
  function toNamed(event: SubmitEvent) {
    event.preventDefault();
    const name = trimmedName(named);
    go(async () => {
      const here = called(collections, name);
      if (here !== undefined) return move(null, here.id);
      const put = called((await library.core.archived()).filter((a) => a.what.kind === "collection"), name);
      if (put !== undefined) throw new CoreError({ kind: "badInput", message: `${put.name} is archived. Restore it from Archived first, or give another name.` });
      return create(name);
    });
  }
</script>

<dialog bind:this={dialog} aria-labelledby="{id}-title" aria-describedby="{id}-note" onclose={saving.closed} oncancel={saving.cancel} data-move-dialog>
  <h2 id="{id}-title">Move {moving.length === 1 ? moving[0]?.name : plural(moving.length, "deck")}</h2>
  <p class="note" id="{id}-note">Everything inside {moving.length === 1 ? "it moves" : "them moves"} too.</p>
  <form class="new" onsubmit={toNamed}>
    <input bind:value={named} autocomplete="off" spellcheck="false" dir="auto" placeholder="New collection" aria-label="Name a new collection" data-new-collection />
    <button class="btn" disabled={saving.busy}>Create and move</button>
  </form>
  <label class="field">
    Find a deck
    <!-- svelte-ignore a11y_autofocus -->
    <input type="search" bind:value={query} autocomplete="off" spellcheck="false" placeholder="Name of a deck" autofocus />
  </label>
  {#if saving.problem}<p class="problem" role="alert">{saving.problem}</p>{/if}
  <div class="picks" role="group" aria-label="Where to move {moving.length === 1 ? "it" : "them"}">
    {#each targets as target (`${target.parent ?? "top"}/${target.collection ?? "none"}`)}
      <button class="pick" class:top={target.parent === null} style:--indent="{(target.depth * 1.1).toFixed(2)}rem" disabled={target.tag !== null || saving.busy} data-pick={target.parent ?? target.collection ?? "none"} onclick={() => pick(target)}>
        <span class="what">
          <span class="name" dir="auto">{target.parent === null && target.collection !== null ? `${target.name}, at the top` : target.name}</span>
          {#if target.path}<span class="path" dir="auto">{target.path}</span>{/if}
        </span>
        {#if target.tag}<small>{target.tag}</small>{/if}
      </button>
    {:else}
      <p class="none">No deck called “{query.trim()}”.</p>
    {/each}
  </div>
  <div class="acts">
    <button type="button" class="btn" disabled={saving.busy} onclick={() => dialog.close()}>Cancel</button>
  </div>
</dialog>

<style>
  dialog {
    width: min(28rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 1.25rem;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--ink);
    box-shadow: var(--shadow-raised);
  }

  /* The list scrolls in the flexible row and Cancel stays below it, with or
     without a problem shown: an empty problem row takes no height. */
  dialog[open] {
    display: grid;
    grid-template-rows: auto auto auto auto auto minmax(0, 1fr) auto;
  }

  dialog::backdrop {
    background: var(--scrim);
  }

  h2 {
    margin: 0 0 0.375rem;
    font-size: 1.1875rem;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  .note {
    margin: 0 0 1rem;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .field {
    display: grid;
    gap: 0.375rem;
    font-weight: 600;
    font-size: 0.875rem;
  }

  .new {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-bottom: 1rem;
  }

  .new input {
    flex: 1 1 9rem;
    min-width: 0;
  }

  .field input,
  .new input {
    min-height: 2.75rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: var(--radius);
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
    font-weight: 400;
    font-size: 1rem;
  }

  .problem {
    grid-row: 5;
    margin: 0.5rem 0 0;
    color: var(--danger);
    font-size: 0.875rem;
  }

  .picks {
    grid-row: 6;
    display: grid;
    align-content: start;
    min-height: 0;
    margin-top: 0.75rem;
    overflow: auto;
  }

  .pick {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    min-height: 2.75rem;
    padding: 0.25rem 0.75rem 0.25rem calc(0.75rem + var(--indent, 0rem));
    border: 0;
    border-radius: calc(var(--radius) - 2px);
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
    text-align: start;
    cursor: pointer;
  }

  .pick:not(:disabled):hover,
  .pick:focus-visible {
    background: var(--select);
    outline: none;
  }

  .pick:disabled {
    color: var(--muted);
    cursor: default;
  }

  .top .name {
    font-weight: 600;
  }

  .what {
    display: grid;
    min-width: 0;
  }

  .name {
    overflow-wrap: anywhere;
  }

  .path {
    color: var(--muted);
    font-size: 0.8125rem;
  }

  small {
    flex: none;
    color: var(--muted);
    font-size: 0.75rem;
  }

  .none {
    margin: 0.5rem 0;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .acts {
    grid-row: 7;
    display: flex;
    justify-content: flex-end;
    margin-top: 1rem;
  }

  .btn {
    min-height: 2.75rem;
    padding: 0 1.125rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    font-size: 0.9375rem;
    cursor: pointer;
  }
</style>
