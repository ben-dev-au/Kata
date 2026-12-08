<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck's settings: its name, its collection (decision 43), and the
     language its new code blocks start in. -->
<script module lang="ts">
  /**
   * The moves asked for, from every settings page, saved one after another
   * so the last one chosen lands last: a page that closes sends its choice
   * as it goes, and the next page's must wait for it.
   */
  let moves = Promise.resolve();
</script>

<script lang="ts">
  import { onDestroy } from "svelte";
  import { isGone } from "../core/api";
  import { LANGUAGE_CHOICES } from "../editor/code-blocks";
  import NameDialog from "../names/NameDialog.svelte";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";

  const { params }: { params: Params } = $props();
  const { library } = useApp();
  const id = (() => params["id"] ?? "")();
  const deck = $derived(library.deck(id));
  let renaming = $state(false);
  let renameButton = $state<HTMLButtonElement>();
  let problem = $state("");
  /** Bumped when a move fails, to draw the choices again from what is saved. */
  let attempt = $state(0);

  let languageProblem = $state("");

  async function setLanguage(language: string) {
    languageProblem = "";
    try {
      await library.core.setDeckLanguage(id, language);
    } catch (error) {
      if (isGone(error)) {
        // The deck was deleted elsewhere: read again, and the page shows it
        // gone; if that read fails, say so here.
        await library.settle();
        if (library.deck(id)) {
          languageProblem = DECK_GONE;
          attempt += 1;
        }
        return;
      }
      languageProblem = "Kata couldn't change the language. Try again.";
      attempt += 1;
      return;
    }
    await library.settle();
  }

  const DECK_GONE = "This deck has been deleted, perhaps on another device.";

  /**
   * What a move that found something deleted says, after reading again. A
   * deck shown as gone needs no words; a move to no collection can only
   * find the deck gone; and after a failed read, either may be.
   */
  function goneSays(collection: string | null): string {
    if (!library.deck(id)) {
      return "";
    }
    if (collection === null) {
      return DECK_GONE;
    }
    return library.unread
      ? "This deck or that collection has been deleted, perhaps on another device."
      : "That collection has been deleted, perhaps on another device.";
  }

  async function rename(name: string) {
    await library.core.renameDeck(id, name);
    await library.settle();
  }

  /** How long a choice must stay before the deck moves: arrow keys pass through each choice on the way. */
  const SETTLE_MS = 600;
  /** The collection chosen and not yet asked for, if any. */
  let chosen: { collection: string | null } | null = null;
  let settle: ReturnType<typeof setTimeout> | undefined;
  /**
   * The last choice, shown until its move lands, so an earlier move landing
   * meanwhile doesn't flick the radios back.
   */
  let shown = $state<{ collection: string | null } | null>(null);
  const showing = $derived(shown ? shown.collection : (deck?.collection ?? null));

  function choose(collection: string | null) {
    chosen = { collection };
    shown = chosen;
    clearTimeout(settle);
    settle = setTimeout(settled, SETTLE_MS);
  }

  /** Ask for the last choice now: it has stayed, focus has left the choices, or the page is closing. */
  function settled() {
    clearTimeout(settle);
    if (chosen) {
      const { collection } = chosen;
      chosen = null;
      move(collection);
    }
  }

  onDestroy(settled);

  // A phone closes an app from the background: a choice can't wait then.
  function hidden() {
    if (document.visibilityState === "hidden") {
      settled();
    }
  }

  function leaving(event: FocusEvent) {
    const into = event.relatedTarget;
    if (!(into instanceof Node && (event.currentTarget as HTMLElement).contains(into))) {
      settled();
    }
  }

  /** A language chosen waits behind the saves before it, so the last one chosen lands last. */
  function chooseLanguage(language: string) {
    moves = moves.then(() => setLanguage(language));
  }

  function move(collection: string | null) {
    const asked = shown;
    moves = moves.then(async () => {
      await moveNow(collection);
      // Landed or refused: from now the library says where the deck is,
      // unless another choice came meanwhile.
      if (shown === asked) {
        shown = null;
      }
    });
  }

  async function moveNow(collection: string | null) {
    problem = "";
    try {
      await library.core.moveDeck(id, collection);
    } catch (error) {
      if (isGone(error)) {
        // The deck or that collection was deleted elsewhere: read again, so
        // a deleted deck shows as gone and a deleted collection leaves the list.
        await library.settle();
        problem = goneSays(collection);
        attempt += 1;
        return;
      }
      problem = "Kata couldn't move the deck. Try again.";
      attempt += 1;
      return;
    }
    await library.settle();
  }
</script>

<svelte:document onvisibilitychange={hidden} />

{#if deck}
  <PageHead title="Deck settings" back />
  <section aria-labelledby="name-{id}">
    <h2 class="head" id="name-{id}">Name</h2>
    <div class="panel name">
      <span data-settings-name dir="auto">{deck.name}</span>
      <button class="btn" bind:this={renameButton} onclick={() => (renaming = true)}>Rename</button>
    </div>
  </section>
  <fieldset class="collections" onfocusout={leaving}>
    <legend class="head">Collection</legend>
    {#key attempt}<div class="panel">
      {#each library.collections as c (c.id)}
        <label class="pick"><input type="radio" name="collection-{id}" checked={showing === c.id} onchange={() => choose(c.id)} /><span dir="auto">{c.name}</span></label>
      {/each}
      <label class="pick"><input type="radio" name="collection-{id}" checked={showing === null} onchange={() => choose(null)} /><span>No collection</span></label>
    </div>{/key}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  </fieldset>
  <section aria-labelledby="code-{id}">
    <h2 class="head" id="code-{id}">Code</h2>
    {#key attempt}<label class="panel name language"
        ><span>New code blocks</span>
        <select value={deck.codeLanguage} onchange={(e) => chooseLanguage(e.currentTarget.value)}>
          {#each LANGUAGE_CHOICES as choice (choice.id)}<option value={choice.id}>{choice.name}</option>{/each}
        </select></label
      >{/key}
    {#if languageProblem}<p class="problem" role="alert">{languageProblem}</p>{/if}
  </section>
  {#if renaming}
    <NameDialog
      title="Rename deck"
      action="Rename"
      name={deck.name}
      save={rename}
      onclose={() => {
        renaming = false;
        renameButton?.focus();
        // Read again in case the deck went while the dialog was open.
        void library.settle();
      }}
    />
  {/if}
{:else}
  <PageHead title="Deck not found" sub="It may have been deleted on another device." back />
{/if}

<style>
  .head {
    display: block;
    width: 100%;
    margin: 1.25rem 0 0.75rem;
    padding: 0 0 0.5rem;
    box-shadow: inset 0 -1px 0 var(--rule);
    font-size: 1.0625rem;
    font-weight: 700;
  }

  .panel {
    display: grid;
    padding: 0.25rem 0.875rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .language select {
    min-height: 2.25rem;
    padding: 0 0.625rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    font: inherit;
  }

  .name {
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    min-height: 3.5rem;
  }

  .name span {
    font-weight: 600;
    overflow-wrap: anywhere;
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

  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  .pick {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.75rem;
    min-width: 0;
  }

  .pick span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .pick input {
    flex: none;
    width: 1.125rem;
    height: 1.125rem;
    margin: 0;
    accent-color: var(--action);
  }

  .problem {
    margin: 0.5rem 0 0;
    color: var(--danger);
    font-size: 0.875rem;
  }
</style>
