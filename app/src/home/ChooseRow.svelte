<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The row over a list of decks, with Select (decision 194), wherever decks
     are listed: Home, a collection, and a deck with decks inside. Select
     turns to Done, which stays in reach however far down the list goes;
     Escape is Done too, before it goes back a page. -->
<script lang="ts">
  import { onDestroy, tick, type Snippet } from "svelte";
  import { pageIfAny, useApp } from "../nav/context";
  import { covered } from "../nav/covered";
  import { focusIfLost, pageTitle } from "../nav/stray-focus";
  import type { Choosing } from "./choosing.svelte";

  interface Props {
    choosing: Choosing;
    /** Whether there are decks enough to choose among. */
    can: boolean;
    /** What it stands under: Home's panel, a page's title, or the part of a page before it. */
    under: "panel" | "title" | "part";
    /** What the row says. */
    children: Snippet;
    /** What follows Select, until decks are being chosen. */
    after?: Snippet;
  }

  const { choosing, can, under, children, after }: Props = $props();
  const { home, review } = useApp();
  const page = pageIfAny();
  let row = $state<HTMLElement>();
  let button = $state<HTMLButtonElement>();

  // Each page its own, so one beneath another goes on choosing when it is back on top.
  $effect(() => {
    const key = page?.entry.key;
    if (key === undefined || !choosing.on) return;
    home.choosing.add(key);
    return () => void home.choosing.delete(key);
  });

  /** A deck listed on `pane` is found again by its id, as choosing draws it anew; a heading is the same one. */
  const deckId = (el: HTMLElement) => el.dataset["deck"] ?? el.dataset["choose"];
  const decksOn = (pane: HTMLElement) => [...pane.querySelectorAll<HTMLElement>("[data-deck], [data-choose]")];
  const topOf = (el: HTMLElement) => (el.closest(".item, [role=row]") ?? el).getBoundingClientRect().top;

  /**
   * What stays put as decks change height: the first deck in sight under
   * `row`, or past the last one the heading of the first part in sight.
   * Nothing with the list's start in sight, or no list: all over it stays.
   */
  function keptIn(pane: HTMLElement, row: HTMLElement): HTMLElement | undefined {
    // The row leaves with its list; past that, in sight is what the page shows.
    const under = Math.max(row.getBoundingClientRect().bottom, pane.getBoundingClientRect().top) - 1;
    const decks = decksOn(pane);
    const last = decks.at(-1);
    if (!last || topOf(decks[0] ?? last) >= under) return undefined;
    const seen = decks.find((deck) => topOf(deck) >= under);
    if (seen) return seen;
    const end = topOf(last);
    const after = [...pane.querySelectorAll<HTMLElement>("h2:not(dialog h2)")].filter((h) => !row.contains(h) && topOf(h) > end).sort((a, b) => topOf(a) - topOf(b));
    // More of it than a line, so not one all but gone.
    return after.find((h) => (h.closest("section") ?? h).getBoundingClientRect().bottom > under + h.offsetHeight) ?? after.at(-1) ?? last;
  }

  /**
   * Turns choosing on or off with what is being read left where it is: decks
   * are shorter while they are chosen, and an engine's own guess can be
   * hundreds of pixels out.
   */
  async function turn(change: () => void) {
    const pane = row?.closest<HTMLElement>("[data-page]");
    if (!row || !pane) return change();
    const scrolled = pane.scrollTop;
    const kept = keptIn(pane, row);
    const id = kept && deckId(kept);
    const was = kept ? topOf(kept) : 0;
    change();
    await tick();
    const now = id === undefined ? kept : decksOn(pane).find((deck) => deckId(deck) === id);
    pane.scrollTop = now?.isConnected ? pane.scrollTop + topOf(now) - was : scrolled;
  }

  async function stop() {
    await turn(() => choosing.stop());
    // The same button is Select again; with too few decks it's gone, and the title is next.
    (button ?? pageTitle())?.focus({ preventScroll: true });
  }

  /** Choosing ended by no press here: focus stays where it is, unless what had it went. */
  function refocus() {
    if (page?.top && !covered(review)) focusIfLost(pageTitle());
  }

  /**
   * What holds the decks was archived or deleted elsewhere: nothing in it is
   * sorted now. The page calls this before it draws anything for that, or
   * what is being read has already moved.
   */
  export function close(): void {
    if (choosing.on) void turn(() => choosing.stop()).then(refocus);
  }

  // The list went with what held it, deleted elsewhere: it doesn't come back choosing.
  onDestroy(() => {
    if (!choosing.on) return;
    choosing.stop();
    void tick().then(refocus);
  });

  /** Escape in a field is the field's own. */
  const typing = (target: EventTarget | null) => target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && target.type !== "checkbox");

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.defaultPrevented || !choosing.on || page?.top === false || typing(event.target) || covered(review)) return;
    event.preventDefault();
    void stop();
  }
</script>

<svelte:window {onkeydown} />

<div class="row {under}" class:choosing={choosing.on} bind:this={row}>
  {@render children()}
  {#if can || choosing.on}
    <button class="select" class:done={choosing.on} bind:this={button} data-select onclick={() => void (choosing.on ? stop() : turn(() => choosing.start()))}>{choosing.on ? "Done" : "Select"}</button>
  {/if}
  {#if !choosing.on}{@render after?.()}{/if}
</div>

<style>
  .row {
    /* How far it reaches past its list on each side. */
    --aside: 0rem;
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem 0.75rem;
  }

  .panel {
    margin-top: var(--space-part);
  }

  /* As tall with Select as without it, its words where a line by itself would be. */
  .title {
    min-height: 2.125rem;
    margin: -0.75rem 0 1.125rem;
  }

  .part {
    position: relative;
    margin: var(--space-part) 0 var(--space-head);
    padding-bottom: 0.5rem;
    font-size: 1.0625rem;
    font-weight: 700;
  }

  /* The rule under it, as long as its list is wide. */
  .part::after {
    content: "";
    position: absolute;
    inset: auto var(--aside) 0;
    height: 1px;
    background: var(--rule);
  }

  /* As the sort bar beside it is; a taller target than it looks. */
  .select {
    position: relative;
    flex: none;
    min-height: 2.125rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    font-weight: 500;
    font-size: 0.8125rem;
    cursor: pointer;
  }

  .select::after {
    content: "";
    position: absolute;
    inset: -0.3125rem 0;
  }

  .select.done {
    background: var(--action);
    color: var(--action-ink);
    font-weight: 600;
  }

  /* At the screen's edge, past the room the page keeps above, and as wide as
     the page, so no pile shows beside it. */
  .choosing {
    --aside: 1.125rem;
    position: sticky;
    top: -1.25rem;
    z-index: 3;
    margin-inline: calc(-1 * var(--aside));
    padding: 0.5rem var(--aside);
    background: var(--bg);
  }

  :global(.wide) .choosing {
    --aside: 2.75rem;
    top: -2.125rem;
  }

  /* The room it takes for itself comes from around it, so nothing moves as choosing begins. */
  .panel.choosing {
    margin-block: calc(var(--space-part) - 0.5rem) -0.5rem;
  }

  .title.choosing {
    margin-block: -1.25rem 0.625rem;
  }

  .part.choosing {
    margin-top: calc(var(--space-part) - 0.5rem);
  }

  /* In a column: only as far as its piles reach. */
  :global(.wide) .part.choosing {
    --aside: 0.75rem;
  }
</style>
