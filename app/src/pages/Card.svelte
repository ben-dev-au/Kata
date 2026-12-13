<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A card on its own, to read: front and back as the core renders them,
     and Edit to change it. -->
<script lang="ts">
  import CardHtml from "../card/CardHtml.svelte";
  import type { CardView } from "../core/api";
  import StateMark from "../list/StateMark.svelte";
  import { STATE_NAMES } from "../list/states";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";

  const { params }: { params: Params } = $props();
  const { library, router } = useApp();
  const id = (() => params["id"] ?? "")();
  let view = $state<CardView | null | undefined>(undefined);
  let failed = $state(false);

  // Read when shown, and again after each change to the library. Only the
  // newest read is shown: an older one answering late is dropped.
  let reads = 0;
  $effect(() => {
    void library.changes;
    reads += 1;
    const read = reads;
    library.core.card(id).then(
      (card) => {
        if (read === reads) {
          view = card;
          failed = false;
        }
      },
      () => {
        if (read === reads) {
          failed = true;
        }
      },
    );
  });

  const deckName = $derived(view ? (library.deck(view.deck)?.name ?? "") : "");
</script>

{#if failed}
  <PageHead title="Card" sub="Kata couldn't read this card. Go back and try again." back />
{:else if view === null}
  <PageHead title="Card not found" sub="It may have been deleted on another device." back />
{:else if view}
  <PageHead title="Card" back />
  <div class="actions">
    <button class="edit" data-edit-card onclick={(e) => router.push("editor", { id }, e.currentTarget)}>Edit</button>
  </div>
  <p class="about">
    <span class="state"><StateMark state={view.state} /><span data-card-state>{STATE_NAMES[view.state]}</span></span>
    <span class="deck" data-card-deck dir="auto">{deckName}</span>
  </p>
  <section class="side" data-side="front" aria-label="Front">
    <CardHtml html={view.frontHtml} />
  </section>
  <section class="side" data-side="back" aria-label="Back">
    <CardHtml html={view.backHtml} />
    {#if view.extraHtml}
      <div class="extra"><CardHtml html={view.extraHtml} /></div>
    {/if}
  </section>
{:else}
  <PageHead title="Card" back />
{/if}

<style>
  .actions {
    display: flex;
    margin: -0.5rem 0 1rem;
  }

  .edit {
    min-height: 2.5rem;
    padding: 0 1.125rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }

  .about {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
    margin: -0.75rem 0 1rem;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .state {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
  }

  .deck {
    overflow-wrap: anywhere;
  }

  .side {
    padding: 1rem 1.125rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .side + .side {
    margin-top: 0.75rem;
  }

  .extra {
    margin-top: 0.875rem;
    padding-top: 0.875rem;
    box-shadow: inset 0 1px 0 var(--rule);
    color: var(--muted);
  }
</style>
