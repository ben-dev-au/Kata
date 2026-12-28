<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A collection: its top decks as piles, each with the decks inside it,
     sorted as Home is. -->
<script lang="ts">
  import { isGone } from "../core/api";
  import { dayText } from "../home/card";
  import ChooseRow from "../home/ChooseRow.svelte";
  import ChosenBar from "../home/ChosenBar.svelte";
  import { Choosing } from "../home/choosing.svelte";
  import StackTree from "../home/StackTree.svelte";
  import { buildTree, sortTree } from "../home/tree";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import { covered } from "../nav/covered";
  import { NO_COLLECTION } from "../nav/page-names";
  import PageHead from "./PageHead.svelte";
  import NameDialog from "../names/NameDialog.svelte";
  import AskDialog, { type Answer } from "../names/AskDialog.svelte";
  import Icon from "../nav/Icon.svelte";

  const { params, entryKey }: { params: Params; entryKey: number } = $props();
  const { router, library, review, home, motion } = useApp();
  const id = $derived(params["id"] ?? "none");
  const name = $derived(id === "none" ? NO_COLLECTION : (library.collection(id)?.name ?? "Collection"));
  const learnDay = $derived(library.date === null ? new Date().toISOString().slice(0, 10) : dayText(library.date));
  const tops = $derived(
    sortTree(
      buildTree(library.decks, learnDay).filter((node) => node.deck.collection === (id === "none" ? null : id)),
      home.sort,
    ),
  );
  /** Its decks being chosen, to move, archive or delete together (decision 194). */
  const choosing = new Choosing(() => tops);
  let chooseRow = $state<ReturnType<typeof ChooseRow>>();
  $effect.pre(() => {
    if (id !== "none" && !library.collection(id)) chooseRow?.close();
  });
  const count = $derived(library.decksIn(id === "none" ? null : id).length);
  const now = $derived.by(() => {
    void library.changes;
    return Date.now();
  });

  let asking = $state<"archive" | "rename" | "delete" | null>(null);
  /** What the collection holds, archived decks included, and how many of those this page doesn't list, read as Delete asks. */
  let holds = $state.raw({ decks: 0, cards: 0, unseen: 0 });
  /** The count failed: Delete doesn't ask on a guess, which could leave archived decks out. */
  let countFailed = $state(false);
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
        leave();
      },
    },
  ];

  /** Back from this page, unless it was left while a write was saving: then nothing else is closed. */
  function leave() {
    if (router.current.key === entryKey) router.back();
  }

  /** Whether its decks go too is asked each time (decision 195). */
  const remove = (label: string, kind: Answer["kind"], keepDecks: boolean): Answer => ({
    label,
    kind,
    act: async () => {
      await library.core.deleteCollection(id, keepDecks);
      await library.settle();
      leave();
    },
  });
  const deleteAnswers = $derived(holds.decks === 0 ? [remove("Delete", "danger", true)] : [remove("Keep the decks", "quiet", true), remove("Delete everything", "danger", false)]);

  /** Counts the asks, so a count that comes after another was made is left. */
  let asks = 0;

  async function ask(what: "archive" | "rename" | "delete", from: HTMLElement) {
    asks += 1;
    const mine = asks;
    asker = from;
    countFailed = false;
    if (what === "delete") {
      const counted = await library.core.collectionCounts(id).catch(async (error: unknown) => {
        // The page says so once it's read again.
        if (isGone(error)) await library.settle();
        return null;
      });
      // Asked over another page, it would be there unseen.
      if (mine !== asks || router.current.key !== entryKey || covered(review)) return;
      countFailed = counted === null;
      if (counted === null) return;
      holds = { ...counted, unseen: counted.decks - count };
    }
    asking = what;
  }

  async function rename(name: string) {
    await library.core.renameCollection(id, name);
    await library.settle();
  }

  function asked() {
    asking = null;
    if (asker?.isConnected) asker.focus();
  }
</script>

<PageHead title={name} back />
<ChooseRow bind:this={chooseRow} {choosing} can={count > 1} under="title">
  <p class="kind" data-kind>
    {#if id === "none"}{plural(count, "deck")}{:else}<Icon name="folder" />Collection, {plural(count, "deck")}{/if}
  </p>
</ChooseRow>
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
    choosing={choosing.on ? choosing : null}
  />
{/if}
<!-- Not beside the same words for the decks chosen. -->
{#if id !== "none" && library.collection(id) && !choosing.on}
  <div class="more">
    <button class="act" data-rename-collection onclick={(e) => void ask("rename", e.currentTarget)}><Icon name="text" />Rename</button>
    <button class="act" data-archive-collection onclick={(e) => void ask("archive", e.currentTarget)}><Icon name="archive" />Archive</button>
    <button class="act" data-delete-collection onclick={(e) => void ask("delete", e.currentTarget)}><Icon name="bin" />Delete</button>
  </div>
  {#if countFailed}<p class="problem" role="alert">Kata couldn't count what's in it. Try Delete again.</p>{/if}
{/if}
{#if choosing.on}<ChosenBar {choosing} />{/if}
{#if asking === "rename"}
  <NameDialog title="Rename collection" action="Rename" {name} save={rename} goneSays="This collection has been deleted, perhaps on another device." onclose={asked} />
{:else if asking === "delete"}
  <AskDialog
    title="Delete {name}?"
    body={holds.decks === 0 ? "It's empty. You can bring it back from Recently deleted for 30 days." : `It holds ${plural(holds.decks, "deck")}${holds.unseen > 0 ? ` (${holds.unseen.toLocaleString("en-AU")} archived)` : ""} and ${plural(holds.cards, "card")}. Delete ${holds.decks === 1 ? "that" : "those"} too, or keep the ${holds.decks === 1 ? "deck" : "decks"}? You can bring back what you delete from Recently deleted for 30 days.`}
    answers={deleteAnswers}
    onclose={asked}
  />
{:else if asking === "archive"}
  <AskDialog title="Archive {name}?" body="It and its {plural(count, "deck")} leave Home and today's reviews. Everything is kept, with its history. Restore it any time from Archived." answers={archiveAnswers} onclose={asked} />
{/if}

<style>
  /* Where a page's own line goes, under its title. */
  .kind {
    display: flex;
    align-items: center;
    gap: 0.375rem;
    margin: 0;
    color: var(--muted);
    font-size: 0.9375rem;
  }

  .kind :global(.icon) {
    width: 1.125rem;
    height: 1.125rem;
  }

  .more {
    display: flex;
    flex-wrap: wrap;
    gap: 0.625rem;
    /* Past the last pile's own step below it, 24 px in all. */
    margin-top: var(--space-head);
  }

  .empty + .more {
    margin-top: var(--space-part);
  }

  .problem {
    color: var(--danger);
  }

  .act {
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
