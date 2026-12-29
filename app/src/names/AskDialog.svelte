<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A question before something that changes a lot: archiving or deleting a
     deck, saying how much it takes. Each answer is a button; Cancel closes.
     An answer that fails says so and stays open. -->
<script lang="ts" module>
  export interface Answer {
    readonly label: string;
    readonly kind: "quiet" | "go" | "danger";
    /** Act on it; the dialog closes once this settles. */
    readonly act: () => Promise<void>;
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { isGone } from "../core/api";
  import { Saving } from "./saving.svelte";

  interface Props {
    title: string;
    body: string;
    answers: readonly Answer[];
    /** What to say when an answer finds something deleted elsewhere. */
    goneSays?: string;
    onclose: () => void;
  }

  const { title, body, answers, goneSays = "It has been deleted, perhaps on another device.", onclose }: Props = $props();
  let dialog: HTMLDialogElement;
  const saving = new Saving(() => dialog, () => onclose());
  const id = $props.id();

  onMount(() => {
    dialog.showModal();
  });

  const answer = (a: Answer) => saving.run(a.act, (error) => (isGone(error) ? goneSays : "Kata couldn't do that. Try again."));
</script>

<dialog bind:this={dialog} aria-labelledby="{id}-title" aria-describedby="{id}-body" onclose={saving.closed} oncancel={saving.cancel} data-ask>
  <h2 id="{id}-title">{title}</h2>
  <p id="{id}-body">{body}</p>
  {#if saving.problem}<p class="problem" role="alert">{saving.problem}</p>{/if}
  <div class="acts">
    <button type="button" class="btn" disabled={saving.busy} onclick={() => dialog.close()}>Cancel</button>
    {#each answers as a (a.label)}
      <button type="button" class="btn {a.kind}" disabled={saving.busy} onclick={() => answer(a)}>{a.label}</button>
    {/each}
  </div>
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
    margin: 0 0 0.5rem;
    font-size: 1.1875rem;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  p {
    margin: 0;
    line-height: 1.45;
  }

  .problem {
    margin-top: 0.5rem;
    color: var(--danger);
    font-size: 0.875rem;
  }

  .acts {
    display: flex;
    flex-wrap: wrap;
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

  .go {
    background: var(--action);
    box-shadow: none;
    color: var(--action-ink);
  }

  /* Red at the edge, ink for the words, so they keep their contrast. */
  .danger {
    background: color-mix(in srgb, var(--danger) 16%, var(--surface));
    box-shadow: inset 0 0 0 2px var(--danger);
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
