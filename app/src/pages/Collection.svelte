<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A collection: its top decks as piles, each with the decks inside it,
     sorted as Home is. -->
<script lang="ts">
  import { dayText } from "../home/card";
  import StackTree from "../home/StackTree.svelte";
  import { buildTree, sortTree } from "../home/tree";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";

  const { params }: { params: Params } = $props();
  const { router, library, home, motion } = useApp();
  const id = $derived(params["id"] ?? "none");
  const name = $derived(id === "none" ? "No collection" : (library.collection(id)?.name ?? "Collection"));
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
</script>

<PageHead title={name} sub={count === 1 ? "1 deck" : `${count.toLocaleString("en-AU")} decks`} back />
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

<style>
  .empty {
    margin: 0;
    padding: 0.875rem 1rem;
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
