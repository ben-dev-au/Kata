<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The card editor as a page: new cards for a deck (`deck`), one at a time
     or many in a table, or one card to change (`id`). -->
<script lang="ts">
  import type { EditableCard } from "../core/api";
  import CardEditor from "../editor/CardEditor.svelte";
  import ManyCards from "../editor/ManyCards.svelte";
  import { useApp } from "../nav/context";
  import type { Params } from "../nav/router.svelte";
  import PageHead from "./PageHead.svelte";

  const { params }: { params: Params } = $props();
  const { library, router } = useApp();
  const id = (() => params["id"] ?? null)();
  const deck = (() => params["deck"] ?? "")();
  let card = $state.raw<EditableCard | null | undefined>(id === null ? null : undefined);
  let failed = $state(false);
  let many = $state(false);
  /** Many cards, once opened, stays open beneath One card, so switching keeps what's written in both. */
  let manyOpened = $state(false);

  // Once open, new cards stay open even if their deck is deleted elsewhere:
  // what is written is kept, and another deck can be chosen.
  let opened = false;
  const showNew = $derived.by(() => {
    if (library.deck(deck)) {
      opened = true;
    }
    return opened;
  });

  // The card is read once: the editor keeps it from then on.
  $effect(() => {
    if (id !== null) {
      library.core.cardForEdit(id).then(
        (read) => (card = read),
        () => (failed = true),
      );
    }
  });
</script>

{#if id === null}
  {#if showNew}
    <PageHead title="New card" back />
    <div class="mode" role="group" aria-label="How many">
      <button aria-pressed={!many} onclick={() => (many = false)}>One card</button>
      <button
        aria-pressed={many}
        onclick={() => {
          many = true;
          manyOpened = true;
        }}>Many cards</button
      >
    </div>
    <div hidden={many}><CardEditor {deck} card={null} /></div>
    {#if manyOpened}
      <div hidden={!many}><ManyCards {deck} /></div>
    {/if}
  {:else}
    <PageHead title="Deck not found" sub="It may have been deleted on another device." back />
  {/if}
{:else if failed}
  <PageHead title="Edit card" sub="Kata couldn't read this card. Go back and try again." back />
{:else if card === null}
  <PageHead title="Card not found" sub="It may have been deleted on another device." back />
{:else if card}
  <PageHead title="Edit card" back />
  <CardEditor deck={card.deck} {card} onreadded={() => router.back()} />
{:else}
  <PageHead title="Edit card" back />
{/if}

<style>
  .mode {
    display: inline-flex;
    gap: 0.25rem;
    margin-bottom: 0.75rem;
    padding: 0.25rem;
    border-radius: 999px;
    background: var(--sunk);
  }

  .mode button {
    min-height: 2rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
  }

  .mode button[aria-pressed="true"] {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
  }
</style>
