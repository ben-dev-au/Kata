<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Move a deck (decision 112): pick the top of a collection or a deck to
     go inside; everything inside it moves too. Typing finds a deck by name.
     Says in one plain line why a move was refused. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { CoreError, isGone, type CollectionSummary, type DeckSummary } from "../core/api";
  import { moveTargets, type Target } from "../home/move";

  interface Props {
    moving: DeckSummary;
    decks: readonly DeckSummary[];
    collections: readonly CollectionSummary[];
    /** Move it; a refusal rejects with the core's `CoreError`. */
    move: (parent: string | null, collection: string | null) => Promise<void>;
    /** Gone, moved or not. */
    onclose: () => void;
  }

  const { moving, decks, collections, move, onclose }: Props = $props();
  let dialog: HTMLDialogElement;
  let query = $state("");
  let problem = $state("");
  let saving = $state(false);
  const id = $props.id();
  const targets = $derived(moveTargets(moving, decks, collections, query));

  onMount(() => {
    dialog.showModal();
  });

  async function pick(target: Target) {
    if (saving || target.tag !== null) return;
    saving = true;
    problem = "";
    try {
      await move(target.parent, target.collection);
      dialog.close();
    } catch (error) {
      const detail = error instanceof CoreError ? error.detail : null;
      problem = isGone(error) ? "That deck has been deleted, perhaps on another device." : detail?.kind === "badInput" ? detail.message : "Kata couldn't move it. Try again.";
    } finally {
      saving = false;
    }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="{id}-title" aria-describedby="{id}-note" onclose={onclose} data-move-dialog>
  <h2 id="{id}-title">Move {moving.name}</h2>
  <p class="note" id="{id}-note">Everything inside it moves too.</p>
  <label class="field">
    Find a deck
    <!-- svelte-ignore a11y_autofocus -->
    <input type="search" bind:value={query} autocomplete="off" spellcheck="false" placeholder="Name of a deck" autofocus />
  </label>
  {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  <div class="picks" role="group" aria-label="Where to move it">
    {#each targets as target (`${target.parent ?? "top"}/${target.collection ?? "none"}`)}
      <button class="pick" class:top={target.parent === null} style:--indent="{(target.depth * 1.1).toFixed(2)}rem" disabled={target.tag !== null || saving} data-pick={target.parent ?? target.collection ?? "none"} onclick={() => pick(target)}>
        <span class="what">
          <span class="name" dir="auto">{target.parent === null ? `${target.name}, at the top` : target.name}</span>
          {#if target.path}<span class="path" dir="auto">{target.path}</span>{/if}
        </span>
        {#if target.tag}<small>{target.tag}</small>{/if}
      </button>
    {:else}
      <p class="none">No deck called “{query.trim()}”.</p>
    {/each}
  </div>
  <div class="acts">
    <button type="button" class="btn" onclick={() => dialog.close()}>Cancel</button>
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
    grid-template-rows: auto auto auto auto minmax(0, 1fr) auto;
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

  .field input {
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
    grid-row: 4;
    margin: 0.5rem 0 0;
    color: var(--danger);
    font-size: 0.875rem;
  }

  .picks {
    grid-row: 5;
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
    grid-row: 6;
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
