<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What can be done with the decks chosen on a page (decision 194): Move to,
     Archive and Delete, at the page's foot. Choosing goes on after each, so
     one group can be sorted after another. -->
<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import { isGone, type DeckSummary } from "../core/api";
  import { trimmedName } from "../core/names";
  import { plural } from "../import/words";
  import AskDialog, { type Answer } from "../names/AskDialog.svelte";
  import MoveDialog from "../names/MoveDialog.svelte";
  import { pageIfAny, useApp } from "../nav/context";
  import { covered } from "../nav/covered";
  import type { Choosing } from "./choosing.svelte";

  const { choosing }: { choosing: Choosing } = $props();
  const { library, review } = useApp();
  const page = pageIfAny();
  const ALL_GONE = "Those decks have been deleted, perhaps on another device.";
  const GONE = "One of those decks has been deleted, perhaps on another device. What's left is still chosen.";
  // Not asked on a guess, which could leave archived decks out.
  const UNCOUNTED = "Kata couldn't count what's in there. Try again.";

  let asking = $state<"move" | "archive" | "delete" | null>(null);
  /** The decks asked about, as they were chosen: they leave the page before the question does. */
  let asked = $state.raw<readonly DeckSummary[]>([]);
  /** What Delete takes, archived decks inside included. */
  let goes = $state.raw({ decks: 0, cards: 0 });
  /** What was done, said once its question has closed. */
  let done = "";
  let opener: HTMLElement | null = null;
  let words = $state<HTMLElement>();

  const ids = () => asked.map((deck) => deck.id);
  const only = $derived(asked.length === 1 ? asked[0]?.name : undefined);
  const named = $derived(only ?? plural(asked.length, "deck"));
  const them = $derived(only === undefined ? "them" : "it");

  /** Counts the asks, so a count that comes after another was made is left. */
  let asks = 0;
  // Nor is one that comes once choosing is over: it was about other decks.
  onDestroy(() => (asks += 1));

  async function ask(what: "move" | "archive" | "delete", from: HTMLElement) {
    if (asking !== null) return;
    asks += 1;
    const mine = asks;
    opener = from;
    done = "";
    choosing.refuse("");
    // Asked over another page, it would be there unseen.
    if (what === "delete" && !(await count(() => mine === asks && page?.top !== false && !covered(review)))) {
      await tick();
      // With none chosen now, the button pressed can't hold the focus.
      if (choosing.chosen.length === 0 && (document.activeElement === from || document.activeElement === document.body)) words?.focus({ preventScroll: true });
      return;
    }
    if (what !== "delete") asked = choosing.chosen;
    asking = what;
  }

  /** Counts what is chosen, again if that changes meanwhile, and keeps both; whether to ask about it, `wanted` still. */
  async function count(wanted: () => boolean): Promise<boolean> {
    for (;;) {
      const chosen = choosing.chosen.map((deck) => deck.id);
      if (chosen.length === 0) return false;
      try {
        const counted = await library.core.deleteCounts(chosen);
        if (!wanted()) return false;
        const now = choosing.chosen;
        if (now.map((deck) => deck.id).join() === chosen.join()) {
          asked = now;
          goes = counted;
          return true;
        }
      } catch (error) {
        if (isGone(error)) await library.settle();
        if (wanted()) choosing.refuse(isGone(error) ? (choosing.chosen.length > 0 ? GONE : ALL_GONE) : UNCOUNTED);
        return false;
      }
    }
  }

  /** Does `change` to the decks asked about. One of them found deleted leaves the rest to be asked about again. */
  async function act(change: () => Promise<unknown>, said: () => string) {
    try {
      await change();
    } catch (error) {
      if (isGone(error)) {
        await library.settle();
        asked = choosing.chosen;
        if (asked.length === 0) {
          // Nothing left to ask about.
          choosing.refuse(ALL_GONE);
          return;
        }
        if (asking === "delete") {
          const counted = await library.core.deleteCounts(ids()).catch(() => null);
          if (counted === null) {
            choosing.refuse(UNCOUNTED);
            return;
          }
          goes = counted;
        }
      }
      throw error;
    }
    done = said();
    await library.settle();
  }

  async function closed() {
    asking = null;
    if (done !== "") choosing.finish(done);
    done = "";
    await tick();
    // With none chosen the buttons wait: what was done is read out instead.
    (choosing.chosen.length > 0 ? opener : words)?.focus({ preventScroll: true });
  }

  function placeName(parent: string | null, collection: string | null): string {
    if (parent !== null) return `moved into ${library.deck(parent)?.name ?? "a deck"}.`;
    return collection === null ? "moved out of any collection." : `moved to ${library.collection(collection)?.name ?? "a collection"}.`;
  }

  const archiveAnswers: Answer[] = [
    { label: "Archive", kind: "go", act: () => act(() => library.core.archiveDecks(ids()), () => `${named} archived. Restore ${them} any time from Archived.`) },
  ];
  const deleteAnswers: Answer[] = [
    { label: "Delete", kind: "danger", act: () => act(() => library.core.deleteDecks(ids()), () => `${named} deleted. Recently deleted keeps ${them} for 30 days.`) },
  ];
  const inside = $derived(goes.decks - asked.length);
</script>

<div class="room"></div>
<div class="bar" role="group" aria-label="Chosen decks" data-chosen-bar>
  <p bind:this={words} tabindex="-1" role="status" data-chosen-words>{choosing.said !== "" ? choosing.said : choosing.chosen.length > 0 ? `${plural(choosing.chosen.length, "deck")} chosen` : "Choose decks to sort"}</p>
  {#if choosing.problem}<p class="problem" role="alert">{choosing.problem}</p>{/if}
  <div class="acts">
    <button class="pill go" disabled={choosing.chosen.length === 0} data-move-chosen onclick={(e) => void ask("move", e.currentTarget)}>Move to</button>
    <button class="pill" disabled={choosing.chosen.length === 0} data-archive-chosen onclick={(e) => void ask("archive", e.currentTarget)}>Archive</button>
    <button class="pill danger" disabled={choosing.chosen.length === 0} data-delete-chosen onclick={(e) => void ask("delete", e.currentTarget)}>Delete</button>
  </div>
</div>

{#if asking === "move"}
  <MoveDialog
    moving={asked}
    decks={library.decks}
    collections={library.collections}
    move={(parent, collection) => act(() => library.core.moveDecks(ids(), parent, collection), () => `${named} ${placeName(parent, collection)}`)}
    create={(name) => act(() => library.core.moveDecksToNew(ids(), name), () => `${named} moved to ${trimmedName(name)}.`)}
    goneSays="Something here has been deleted, perhaps on another device. Check what's left, then try again."
    onclose={() => void closed()}
  />
{:else if asking === "archive"}
  <AskDialog title="Archive {named}?" body="{only === undefined ? "They leave" : "It leaves"} Home and today's reviews, with everything inside. All of it is kept, with its history. Restore {them} any time from Archived." answers={archiveAnswers} goneSays={GONE} onclose={() => void closed()} />
{:else if asking === "delete"}
  <AskDialog
    title="Delete {named}{inside > 0 ? " and everything inside" : ""}?"
    body="{inside > 0 ? `${plural(inside, "deck")} inside, ` : ""}{plural(goes.cards, "card")} and their history go too. You can bring {them} back from Recently deleted for 30 days."
    answers={deleteAnswers}
    goneSays={GONE}
    onclose={() => void closed()}
  />
{/if}

<style>
  /* The page is at least as tall as the screen, so the bar is at its foot
     however short the list, and stays there as decks leave it. */
  :global([data-page] > div:has(> [data-shown-page] > [data-chosen-bar])) {
    display: grid;
    min-height: 100%;
  }

  :global([data-shown-page]:has(> [data-chosen-bar])) {
    display: flex;
    flex-direction: column;
  }

  .room {
    flex: 1 0 var(--space-part);
  }

  /* Over the room the page keeps at its foot. */
  .bar {
    position: sticky;
    bottom: -1.75rem;
    z-index: 4;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 1rem;
    margin-bottom: -1.75rem;
    padding: 0.625rem 0.625rem 0.625rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
  }

  p {
    flex: 1 1 10rem;
    min-width: 0;
    margin: 0;
    font-weight: 600;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }

  .problem {
    flex: 1 1 100%;
    order: 1;
    color: var(--danger);
    font-weight: 400;
    font-size: 0.875rem;
  }

  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  /* Red at the edge, ink for the word, as in the question it asks. */
  .danger {
    background: color-mix(in srgb, var(--danger) 16%, var(--surface));
    box-shadow: inset 0 0 0 2px var(--danger);
  }

  /* Where the tabs are otherwise: along the screen's foot. */
  :global(.app:not(.wide)) .bar {
    bottom: -1.5rem;
    margin: 0 -1.125rem -1.5rem;
    padding: 0.75rem 1.125rem calc(env(safe-area-inset-bottom) + 0.75rem);
    border-radius: 0;
  }

  :global(.app:not(.wide)) p {
    flex-basis: 100%;
  }

  :global(.app:not(.wide)) .acts {
    flex: 1;
  }

  :global(.app:not(.wide)) .pill {
    flex: 1;
    padding: 0 0.5rem;
  }
</style>
