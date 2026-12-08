<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A name for a new deck or collection, or a deck's new name: a modal
     dialog that says in one plain line why the core refused it. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { CoreError, MAX_NAME, type CollectionSummary, type NameProblem } from "../core/api";

  interface Props {
    title: string;
    /** The button that saves: "Create", "Rename". */
    action: string;
    name?: string;
    /** Offer a choice of collection, starting at `collection`. */
    collections?: readonly CollectionSummary[] | null;
    collection?: string | null;
    /** Save; a refused name rejects with the core's `CoreError`. */
    save: (name: string, collection: string | null) => Promise<void>;
    /** What to say when the save finds something deleted elsewhere. */
    goneSays?: string;
    /** Gone, saved or not. */
    onclose: () => void;
  }

  const {
    title,
    action,
    name = "",
    collections = null,
    collection = null,
    save,
    goneSays = "This has been deleted, perhaps on another device.",
    onclose,
  }: Props = $props();

  const SAYS: Record<NameProblem, string> = {
    empty: "Give it a name.",
    long: `Keep the name to ${String(MAX_NAME)} characters or fewer.`,
    control: "Names can't hold tabs, line breaks or hidden marks.",
  };

  let dialog: HTMLDialogElement;
  // The starting values are read once; the form owns them after.
  let typed = $state((() => name)());
  let chosen = $state((() => collection)());
  let problem = $state("");
  /** Whether `problem` is about the name typed, rather than what it goes in. */
  let nameProblem = $state(false);

  // A chosen collection deleted elsewhere leaves the list; so does the
  // choice, and the dialog says why.
  $effect(() => {
    if (collections && chosen !== null && !collections.some((c) => c.id === chosen)) {
      chosen = null;
      problem = goneSays;
      nameProblem = false;
    }
  });
  let saving = $state(false);
  const id = $props.id();

  onMount(() => {
    dialog.showModal();
  });

  async function onsubmit(event: SubmitEvent) {
    event.preventDefault();
    if (saving) {
      return;
    }
    saving = true;
    problem = "";
    nameProblem = false;
    try {
      await save(typed, chosen);
      dialog.close();
    } catch (error) {
      nameProblem = error instanceof CoreError && error.detail.kind === "badName";
      problem = !(error instanceof CoreError)
        ? "Kata couldn't save that. Try again."
        : error.detail.kind === "badName"
          ? SAYS[error.detail.reason]
          : error.detail.kind === "gone"
            ? goneSays
            : "Kata couldn't save that. Try again.";
    } finally {
      saving = false;
    }
  }
</script>

<dialog bind:this={dialog} aria-labelledby="{id}-title" onclose={onclose}>
  <form {onsubmit}>
    <h2 id="{id}-title">{title}</h2>
    <label class="field">
      Name
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={typed} autocomplete="off" spellcheck="false" dir="auto" autofocus aria-invalid={nameProblem} aria-describedby={problem ? `${id}-problem` : undefined} />
    </label>
    {#if problem}
      <p class="problem" id="{id}-problem" role="alert">{problem}</p>
    {/if}
    {#if collections}
      <!-- Another collection picked answers a deleted one. -->
      <fieldset
        onchange={() => {
          if (problem === goneSays) {
            problem = "";
          }
        }}>
        <legend>Collection</legend>
        {#each collections as c (c.id)}
          <label class="pick"><input type="radio" name="collection" value={c.id} bind:group={chosen} /><span dir="auto">{c.name}</span></label>
        {/each}
        <label class="pick"><input type="radio" name="collection" value={null} bind:group={chosen} /><span>No collection</span></label>
      </fieldset>
    {/if}
    <div class="acts">
      <button type="button" class="btn" onclick={() => dialog.close()}>Cancel</button>
      <button type="submit" class="btn primary" disabled={saving}>{action}</button>
    </div>
  </form>
</dialog>

<style>
  dialog {
    width: min(26rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 1.25rem;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--ink);
    box-shadow: var(--shadow-raised);
    overflow: auto;
  }

  dialog::backdrop {
    background: var(--scrim);
  }

  h2 {
    margin: 0 0 1rem;
    font-size: 1.1875rem;
    font-weight: 700;
    overflow-wrap: anywhere;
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
    margin: 0.5rem 0 0;
    color: var(--danger);
    font-size: 0.875rem;
  }

  fieldset {
    display: grid;
    gap: 0.125rem;
    margin: 1rem 0 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }

  legend {
    padding: 0;
    margin-bottom: 0.375rem;
    font-weight: 600;
    font-size: 0.875rem;
  }

  .pick {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.75rem;
    min-width: 0;
  }

  .pick span {
    overflow-wrap: anywhere;
    min-width: 0;
  }

  .pick input {
    flex: none;
    width: 1.125rem;
    height: 1.125rem;
    margin: 0;
    accent-color: var(--action);
  }

  .acts {
    display: flex;
    justify-content: flex-end;
    gap: 0.625rem;
    margin-top: 1.25rem;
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

  .primary {
    background: var(--action);
    box-shadow: none;
    color: var(--action-ink);
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
