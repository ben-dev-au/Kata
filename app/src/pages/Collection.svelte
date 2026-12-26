<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A collection: its top decks as piles, each with the decks inside it,
     sorted as Home is. -->
<script lang="ts">
  import { dayText } from "../home/card";
  import StackTree from "../home/StackTree.svelte";
  import { buildTree, sortTree } from "../home/tree";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import { NO_COLLECTION } from "../nav/page-names";
  import PageHead from "./PageHead.svelte";
  import AskDialog, { type Answer } from "../names/AskDialog.svelte";
  import Icon from "../nav/Icon.svelte";

  const { params, entryKey }: { params: Params; entryKey: number } = $props();
  const { router, library, home, motion } = useApp();
  const id = $derived(params["id"] ?? "none");
  const name = $derived(id === "none" ? NO_COLLECTION : (library.collection(id)?.name ?? "Collection"));
  const learnDay = $derived(library.date === null ? new Date().toISOString().slice(0, 10) : dayText(library.date));
  const tops = $derived(
    sortTree(
      buildTree(library.decks, learnDay).filter((node) => node.deck.collection === (id === "none" ? null : id)),
      home.sort,
    ),
  );
  const count = $derived(library.decksIn(id === "none" ? null : id).length);
  const now = $derived.by(() => {
    void library.changes;
    return Date.now();
  });

  let asking = $state(false);
  let asker: HTMLElement | null = null;
  const plural = (count: number, one: string) => `${count.toLocaleString("en-AU")} ${one}${count === 1 ? "" : "s"}`;
  /** Archiving a collection takes its decks out of Home and review with it (decision 113). */
  const archiveAnswers: Answer[] = [
    {
      label: "Archive",
      kind: "go",
      act: async () => {
        await library.core.setArchived("collection", id, true);
        await library.settle();
        // Unless this page was left while it saved: then nothing else is closed.
        if (router.current.key === entryKey) router.back();
      },
    },
  ];

  function asked() {
    asking = false;
    if (asker?.isConnected) asker.focus();
  }
</script>

<PageHead title={name} back />
<p class="kind" data-kind>
  {#if id === "none"}{plural(count, "deck")}{:else}<Icon name="folder" />Collection, {plural(count, "deck")}{/if}
</p>
{#if tops.length === 0}
  <p class="empty">Nothing here yet. Add a deck when you're ready.</p>
{:else}
  <StackTree
    nodes={tops}
    main={home.main}
    {now}
    isExpanded={(d) => home.isExpanded(d)}
    ontoggle={(d) => home.toggle(d)}
    onopen={(d, from) => router.push("deck", { id: d }, from)}
    reduced={motion.reduced}
  />
{/if}
{#if id !== "none" && library.collection(id)}
  <div class="more">
    <button
      class="archive"
      data-archive-collection
      onclick={(e) => {
        asker = e.currentTarget;
        asking = true;
      }}><Icon name="archive" />Archive collection</button
    >
  </div>
{/if}
{#if asking}
  <AskDialog title="Archive {name}?" body="It and its {plural(count, "deck")} leave Home and today's reviews. Everything is kept, with its history. Restore it any time from Archived." answers={archiveAnswers} onclose={asked} />
{/if}

<style>
  /* Where a page's own line goes, under its title. */
  .kind {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    margin: -0.375rem 0 var(--space-part);
    color: var(--muted);
    font-size: 0.9375rem;
  }

  .kind :global(.icon) {
    width: 1.125rem;
    height: 1.125rem;
  }

  .more {
    display: flex;
    margin-top: 1.5rem;
  }

  .archive {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-size: 0.875rem;
    cursor: pointer;
  }

  .empty {
    margin: 0;
    padding: var(--space-pad);
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
