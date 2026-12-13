<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Quitting while answers or edits are still saving (decision 99): the
     core holds the quit, and this says so, calmly, with Try again and Quit
     anyway. Escape doesn't dismiss it: the app is on its way out. -->
<script lang="ts">
  import type { CoreApi } from "../core/api";
  import { QuitGuard, stillSaving } from "./quit.svelte";

  const { core }: { core: CoreApi } = $props();

  // The core is chosen once, before this is shown.
  const guard = new QuitGuard((() => core)());
  let dialog = $state<HTMLDialogElement | null>(null);
  const id = $props.id();

  $effect(() => guard.watch());

  $effect(() => {
    if (guard.held !== null && dialog && !dialog.open) {
      dialog.showModal();
    }
  });
</script>

{#if guard.held !== null}
  <dialog bind:this={dialog} aria-labelledby="{id}-title" aria-describedby="{id}-why" oncancel={(event) => event.preventDefault()} data-quit>
    <h2 id="{id}-title">{stillSaving(guard.held)}</h2>
    <p id="{id}-why">Kata can't write to your library just now. Try again, or quit and Kata saves them the next time it opens.</p>
    {#if guard.problem}
      <p class="problem" role="alert">{guard.problem}</p>
    {/if}
    <div class="acts">
      <button type="button" class="btn" disabled={guard.busy} onclick={() => void guard.quitAnyway()}>Quit anyway</button>
      <!-- svelte-ignore a11y_autofocus -->
      <button type="button" class="btn primary" disabled={guard.busy} autofocus onclick={() => void guard.tryAgain()}>Try again</button>
    </div>
  </dialog>
{/if}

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
    margin: 0 0 0.75rem;
    font-size: 1.1875rem;
    font-weight: 700;
  }

  p {
    margin: 0;
    line-height: 1.45;
  }

  .problem {
    margin-top: 0.5rem;
    color: var(--muted);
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
