<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Every card that lacks something, under what it lacks, and the one being
     settled. On a phone the list and the card take turns. -->
<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import type { ImportNote, ImportPlan, SettleChoice } from "../core/api";
  import Icon from "../nav/Icon.svelte";
  import CheckCard from "./CheckCard.svelte";
  import { Checks, groupId, type Listed } from "./checks.svelte";
  import type { Choices } from "./choices";
  import Count from "./Count.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import { askAgain, askForSide, settleAll, settleOne, sideOf, takeBack, undoAll, waiting } from "./settle";
  import Unread from "./Unread.svelte";
  import { draftId, firstIn, type ImportView } from "./view.svelte";
  import { checkTitle, keptWords, n, plural } from "./words";

  const { flow, plan, view, typeWords }: { flow: ImportFlow; plan: ImportPlan; view: ImportView; typeWords: string } = $props();
  const checks = new Checks(untrack(() => flow));
  let root = $state<HTMLElement>();
  /** A card is being settled: the lists wait to be read until the next is known. */
  let settling = $state(false);
  let isGone = false;

  $effect(() => {
    const { version } = plan;
    if (!settling) untrack(() => void (checks.readFor !== version && show()));
  });
  onDestroy(() => {
    isGone = true;
    checks.cancel();
  });

  const lists = $derived(checks.lists ?? []);
  const isHere = (one: { key: string }) => one.key === view.checking?.key;
  const shown = (one: Listed) => [...one.notes, ...one.beyond];
  const list = $derived(lists.find((l) => shown(l).some(isHere)));
  const note = $derived(list && shown(list).find(isHere));
  const type = $derived(plan.types.find((t) => t.id === list?.group.type));
  const names = $derived(type?.fields.map((f) => f.name) ?? plan.columns?.names ?? []);
  /** Two groups that lack the same are told apart by their types. */
  const isTwice = (one: Listed) => lists.some((other) => other !== one && checkTitle(other.group.why) === checkTitle(one.group.why));
  const isPhone = () => root?.closest(".app.wide") === null;

  const nameOf = (one: ImportNote) => one.front || one.fields.find((f) => f.text !== "")?.text || "A card with nothing in it";

  /** Lists the cards, with the one chosen among them: the first still to settle, where none is or it's listed no more. */
  async function show() {
    const wanted = view.checking;
    if (!(await checks.read(plan, wanted))) {
      // On a phone an open card hides the way out.
      if (checks.failures > 0 && checks.lists === null) view.isCardOpen = false;
      return;
    }
    if (isGone) return;
    // With nothing listed, a phone shows its way out again.
    if (lists.length === 0) view.isCardOpen = false;
    if (view.checking !== wanted) return;
    if (note === undefined && lists.length > 0) {
      const of = plan;
      const found = await (wanted === null ? null : checks.find(wanted, of).then((it) => it?.card ?? null))?.catch(() => null) ?? (await checks.after(null, of).catch(() => null));
      if (isGone || view.checking !== wanted || plan !== of) return;
      const [first] = lists;
      const [top] = first?.notes ?? [];
      view.checking = found ?? (first === undefined || top === undefined ? null : { key: top.key, path: top.path, group: first.group });
      if (note === undefined) await checks.read(of, view.checking);
    }
    if (view.isWanted) {
      view.isWanted = false;
      await toHeading();
    }
  }

  /** Reads the cards again, and goes to the one open once they are. */
  async function again() {
    const { failures } = checks;
    view.isWanted = true;
    await show();
    // Failed again, nothing is to take the focus later.
    if (checks.failures > failures) view.isWanted = false;
  }

  const toHeading = async () => {
    await tick();
    if (isGone || root === undefined) return;
    root.querySelector<HTMLElement>("[data-section=check-card] h3")?.focus({ preventScroll: true });
    if (isPhone()) root.closest("[data-page]")?.scrollTo(0, 0);
    root.querySelector("[data-check-row][aria-current]")?.scrollIntoView({ block: "nearest" });
  };

  async function open(one: Listed, card: ImportNote) {
    view.settled = null;
    view.deck = null;
    view.checking = { key: card.key, path: card.path, group: one.group };
    view.isCardOpen = true;
    if (isPhone()) await toHeading();
  }

  async function toList() {
    view.isCardOpen = false;
    view.settled = null;
    await toRow();
  }

  async function toRow() {
    await tick();
    const row = root?.querySelector<HTMLElement>("[data-check-row][aria-current]");
    // With nothing listed, the tab is what is left.
    (row ?? root?.closest("[data-page]")?.querySelector<HTMLElement>("[data-tab=check]"))?.focus();
  }

  /** Makes a choice about the card open. What takes it back, or `null` when it can't be planned. */
  async function change(by: (choices: Choices) => Choices): Promise<((choices: Choices) => Choices) | null> {
    let back: ((choices: Choices) => Choices) | null = null;
    settling = true;
    const isPlanned = await flow.choose((before) => {
      const after = by(before);
      back = takeBack(before, after);
      return after;
    });
    // Another choice may have been made since: what is counted is the plan with both.
    await flow.planned();
    return isPlanned && !isGone ? back : null;
  }

  async function settle(choice: SettleChoice, all: boolean) {
    const from = view.checking;
    if (from === null || note === undefined || list === undefined || settling) return;
    view.settled = null;
    const { alone, asks: listed } = list.group;
    const before = plan;
    const name = nameOf(note);
    const ref = { path: note.path, card: note.key };
    const card = note;
    const back = await change((c) => (all ? settleAll(c, type, { ...from.group, alone }, choice) : settleOne(c, ref, from.group, choice, card)));
    const now = flow.plan;
    if (back === null || now === null) {
      settling = false;
      return;
    }
    view.drafts.delete(draftId(from.key, from.group.why));
    /** Those that lack this no more, though they may wait for their other side. */
    const count = listed - (now.checks.find((g) => groupId(g) === groupId(from.group))?.asks ?? 0);
    const isOut = choice === "out";
    const words = !all ? `${name} ${isOut ? "left out" : "kept"}` : isOut ? `${plural(count, "card")} left out` : keptWords(count, count - Math.max(0, waiting(now, from.group) - waiting(before, from.group)), sideOf(from.group.why));
    const it = await checks.find(from, now).catch(() => null);
    // The deck may be another by now, opened from its count.
    if (isGone) return;
    // Given one side, it may lack the other: it stays open for that.
    const isHalfway = it?.asks === true;
    // A deck's own come before those of the others.
    const nextInDeck = view.deck && firstIn(now, view.deck);
    if (nextInDeck === null) view.deck = null;
    const next = isHalfway ? it.card : (nextInDeck ?? (await checks.after(from, now).catch(() => null)));
    await checks.read(now, next ?? from);
    if (isGone) return;
    // What was opened meanwhile stays open.
    const isStill = view.checking === from;
    if (isStill && next !== null) view.checking = next;
    if (isStill && next === null) view.isCardOpen = false;
    if (all ? count > 0 : !isHalfway) view.settled = { words, back, card: from };
    settling = false;
    if (!isStill) return;
    if (next === null && isPhone()) await toRow();
    else await toHeading();
  }

  /** Takes back how the card open was settled, or, while it waits for its other side, what it was given for `side`. */
  async function undo(all: boolean, side?: "front" | "back") {
    const from = view.checking;
    if (from === null || note === undefined || settling) return;
    view.settled = null;
    const ref = { path: note.path, card: note.key };
    let isListed = true;
    const back = await change((c) => (all ? undoAll(c, type, from.group) : side === undefined ? askAgain(c, ref, from.group) : askForSide(c, ref, from.group.type, side)));
    const now = flow.plan;
    if (back !== null && now !== null) {
      // Taken back, it may lack what it did before anything was given.
      const found = await checks.find(from, now).catch(() => null);
      if (isGone) return;
      if (view.checking === from && found !== null) view.checking = found.card;
      await checks.read(now, view.checking);
      if (isGone) return;
      if (found === null && view.checking === from) {
        // Listed no more, as when its type is left out: on to another.
        isListed = false;
        view.isCardOpen = false;
        await show();
      }
    }
    settling = false;
    if (!isListed && (isPhone() || lists.length === 0)) await toRow();
    else await toHeading();
  }
</script>

{#snippet line(one: Listed, card: ImportNote)}
  <button type="button" aria-current={isHere(card) ? "true" : undefined} onclick={() => void open(one, card)} data-check-row={card.key}>
    <span dir="auto">{nameOf(card)}</span>
    {#if card.check?.stands === "kept"}<small class="kept"><Icon name="tick" />Kept</small>{:else if card.check?.stands === "left"}<small>Left out</small>{:else}<i><Icon name="chevron" /></i>{/if}
  </button>
{/snippet}

<div class="check" class:opened={view.isCardOpen} bind:this={root} data-check>
  {#if checks.lists === null}
    {#if checks.failures > 0}<div class="failed"><Unread words="These cards couldn't be read." failures={checks.failures} onagain={() => void again()} /></div>{/if}
  {:else if lists.length === 0}
    <h3>Nothing to check</h3>
  {:else}
    <nav aria-label="Cards to check">
      {#if checks.failures > 0}<div class="failed"><Unread words="These cards couldn't be read." failures={checks.failures} onagain={() => void again()} /></div>{/if}
      {#each lists as one (groupId(one.group))}
        {@const { hidden, next } = checks.rest(one)}
        <section data-check-group={groupId(one.group)}>
          <header>
            <h3>{checkTitle(one.group.why)}{#if isTwice(one)}<small dir="auto">{plan.types.find((t) => t.id === one.group.type)?.name}</small>{/if}</h3>
            <Count count={one.group.asks} done="All settled" />
          </header>
          {#each one.notes as card (card.key)}{@render line(one, card)}{/each}
          {#if hidden > 0}<button type="button" class="more" onclick={() => void checks.more(one, plan, view.checking)} data-check-more>Show {n(next)} more</button>{/if}
          {#each one.beyond as card (card.key)}{@render line(one, card)}{/each}
        </section>
      {/each}
    </nav>
    <div class="side">
      <button type="button" class="back" onclick={() => void toList()} data-check-list><Icon name="back" />To check</button>
      {#if note && list}
        {#key `${note.key} ${note.check?.why ?? ""}`}<CheckCard {flow} {note} {list} {type} {typeWords} {names} drafts={view.drafts} behind={settling || flow.planning || checks.readFor !== plan.version} onsettle={(choice, all) => void settle(choice, all)} onundo={(all, side) => void undo(all, side)} />{/key}
      {/if}
    </div>
  {/if}
</div>

<style>
  .check {
    display: grid;
    grid-template-columns: minmax(12rem, 19rem) minmax(20rem, 1fr);
    gap: 1.5rem;
    align-items: start;
  }

  h3 {
    margin: 0;
    font-size: 1.1875rem;
    font-weight: 700;
    line-height: 1.3;
  }

  nav {
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  section + section {
    border-top: 1px solid var(--rule);
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    min-height: 3rem;
    padding: 0.5rem 1rem;
  }

  h3 small {
    display: block;
    color: var(--muted);
    font-size: 0.875rem;
    font-weight: 400;
    overflow-wrap: anywhere;
  }

  section button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    width: 100%;
    min-height: 2.75rem;
    padding: 0 1rem;
    border: 0;
    background: none;
    text-align: start;
    cursor: pointer;
  }

  section button:hover {
    background: var(--soft);
  }

  section button > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  section button > small {
    display: flex;
    flex: none;
    align-items: center;
    gap: 0.25rem;
    color: var(--muted);
    font-size: 0.875rem;
    font-weight: 400;
  }

  section .kept {
    color: var(--done);
  }

  section button :global(.icon) {
    width: 1rem;
    height: 1rem;
  }

  [aria-current] {
    background: var(--select);
    font-weight: 600;
  }

  [aria-current]:hover {
    background: var(--select);
  }

  .failed {
    padding: 0.5rem 1rem;
  }

  section .more {
    text-decoration: underline;
    text-underline-offset: 0.15em;
  }

  /* The way in to a card, where the card isn't beside the list. */
  i {
    display: none;
    color: var(--muted);
  }

  /* Beside the list wherever that is scrolled to. */
  .side {
    position: sticky;
    top: 1rem;
    display: grid;
    gap: 0.75rem;
    min-width: 0;
  }

  .back {
    display: none;
  }

  :global(.app:not(.wide)) .check {
    grid-template-columns: minmax(0, 1fr);
  }

  :global(.app:not(.wide)) .check.opened nav,
  :global(.app:not(.wide)) .check:not(.opened) .side {
    display: none;
  }

  :global(.app:not(.wide)) .side {
    position: static;
  }

  :global(.app:not(.wide)) i {
    display: inline-flex;
  }

  :global(.app:not(.wide)) [aria-current] {
    background: none;
    font-weight: 400;
  }

  :global(.app:not(.wide)) .back {
    display: inline-flex;
    align-items: center;
    justify-self: start;
    gap: 0.25rem;
    min-height: 2.75rem;
    padding: 0 0.5rem 0 0;
    border: 0;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  .back :global(.icon) {
    width: 1.125rem;
    height: 1.125rem;
  }
</style>
