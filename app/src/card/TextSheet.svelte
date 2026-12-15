<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- "Show all": a long field kept as a text file when it was imported,
     shown whole as text. Close goes back to the card. -->
<script lang="ts">
  import { onMount } from "svelte";

  const { name, read, onclose }: { name: string; read: (name: string) => Promise<string>; onclose: () => void } = $props();
  let dialog: HTMLDialogElement;
  let text = $state<string | null>(null);
  let failed = $state(false);
  const id = $props.id();

  onMount(() => {
    dialog.showModal();
    read(name).then(
      (found) => (text = found),
      () => (failed = true),
    );
  });
</script>

<dialog bind:this={dialog} aria-labelledby="{id}-title" {onclose} data-text-sheet>
  <div class="head">
    <h2 id="{id}-title">All of it</h2>
    <button type="button" class="close" onclick={() => dialog.close()}>Close</button>
  </div>
  {#if failed}
    <p class="problem" role="alert">This text couldn't be read. It may not have reached this device yet.</p>
  {:else if text === null}
    <p class="note">Reading…</p>
  {:else}
    <pre dir="auto" data-text>{text}</pre>
  {/if}
</dialog>

<style>
  dialog {
    width: min(40rem, calc(100vw - 2rem));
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

  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
  }

  h2 {
    margin: 0;
    font-size: 1.0625rem;
  }

  .close {
    min-height: 2.75rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }

  pre {
    margin: 1rem 0 0;
    font-family: var(--font-sans);
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .note {
    color: var(--muted);
  }

  .problem {
    color: var(--danger);
  }
</style>
