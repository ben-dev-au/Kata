<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A card on its own, to read: front and back as the core renders them,
     Edit to change it, and Suspend to stop it being asked. -->
<script lang="ts">
  import CardHtml from "../card/CardHtml.svelte";
  import { brokenSays } from "../card/picture";
  import { isGone, type CardView } from "../core/api";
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

  /** Suspending or bringing back, while it saves; and why it couldn't. */
  let saving = false;
  let problem = $state(false);

  async function suspend(on: boolean) {
    if (saving) return;
    saving = true;
    problem = false;
    try {
      await library.core.suspendCard(id, on);
      await library.settle();
    } catch (error) {
      // Deleted meanwhile: the page says so once it reads again.
      if (isGone(error)) void library.settle();
      else problem = true;
    } finally {
      saving = false;
    }
  }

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
    <button class="suspend" data-suspend-card onclick={() => void suspend(!view?.suspended)}>{view.suspended ? "Bring back" : "Suspend"}</button>
  </div>
  {#if problem}<p class="problem" role="alert" data-suspend-problem>Kata couldn't save that. Try again.</p>{/if}
  <p class="about">
    <span class="state"><StateMark state={view.suspended ? "suspended" : view.state} /><span data-card-state aria-live="polite">{view.suspended ? "Suspended: not asked until you bring it back" : STATE_NAMES[view.state]}</span></span>
    <span class="deck" data-card-deck dir="auto">{deckName}</span>
  </p>
  {#if view.tags.length > 0}
    <ul class="tags" aria-label="Tags" data-card-tags>
      {#each view.tags as tag, i (i)}<li dir="auto">{tag}</li>{/each}
    </ul>
  {/if}
  <section class="side" data-side="front" aria-label="Front">
    <CardHtml html={view.frontHtml} />
    {#if view.brokenBoxes.length > 0}
      <div class="broken" data-broken-boxes>
        <p>{brokenSays(view.brokenBoxes.length)} Edit the card to mend it.</p>
        {#each view.brokenBoxes as text, i (i)}<code>{text}</code>{/each}
      </div>
    {/if}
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
    flex-wrap: wrap;
    gap: 0.5rem;
    margin: -0.5rem 0 0.75rem;
  }

  .edit,
  .suspend {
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

  .suspend {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
  }

  .broken {
    margin-top: 1rem;
    font-size: 0.875rem;
  }

  .broken p {
    margin: 0 0 0.375rem;
  }

  .broken code {
    display: block;
    overflow-wrap: anywhere;
  }

  .problem {
    margin: 0 0 1rem;
    font-size: 0.875rem;
  }

  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
    margin: 0 0 1rem;
    padding: 0;
    list-style: none;
  }

  .tags li {
    max-width: 100%;
    padding: 0.1875rem 0.625rem;
    border-radius: 999px;
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--muted);
    font-size: 0.8125rem;
    overflow-wrap: anywhere;
  }

  .about {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
    margin: 0 0 1rem;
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
