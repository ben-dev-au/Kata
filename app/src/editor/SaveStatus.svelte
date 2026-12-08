<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Whether an open card is saved, and the question when it changed or
     went elsewhere meanwhile. Nothing is saved over the other window's
     change until one is chosen. -->
<script lang="ts">
  import { DECK_GONE, type CardSaver } from "./saver.svelte";

  interface Props {
    saver: CardSaver;
    onkeep: () => void;
    onuse: () => void;
    onaddagain: () => void;
  }

  const { saver, onkeep, onuse, onaddagain }: Props = $props();
</script>

{#if saver.state === "changedElsewhere"}
  <div class="asked" role="alert" data-changed-elsewhere>
    <p><b>This card changed in another window.</b> Keep what's here, or use the card as it was saved there.</p>
    <div class="choices">
      <button onclick={onkeep}>Keep mine</button>
      <button onclick={onuse}>Use theirs</button>
    </div>
  </div>
{:else if saver.state === "gone"}
  <div class="asked" role="alert" data-card-gone>
    <p><b>This card was deleted in another window.</b> What you wrote is still here.</p>
    <div class="choices"><button onclick={onaddagain}>Add it as a new card</button></div>
  </div>
{:else if saver.state === "deckGone"}
  <p class="state failed" role="alert"><span data-save-state>{DECK_GONE}</span></p>
{:else if saver.state === "failed"}
  <p class="state failed" role="alert">
    <span data-save-state>Kata couldn't save this card.</span>
    <button onclick={() => void saver.flush()}>Try again</button>
  </p>
{:else}
  <p class="state" aria-live="polite"><span data-save-state>{saver.state === "saved" ? "Saved" : "Saving…"}</span></p>
{/if}

<style>
  .state {
    margin: 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .failed {
    color: var(--ink);
  }

  .asked {
    padding: 0.75rem 0.875rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: inset 0 0 0 1.5px var(--learn), var(--shadow);
  }

  .asked p {
    margin: 0 0 0.5rem;
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  button {
    min-height: 2.25rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    cursor: pointer;
  }

  .failed button {
    margin-inline-start: 0.5rem;
    background: none;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
</style>
