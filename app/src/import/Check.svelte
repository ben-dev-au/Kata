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
  import { askAgain, settleAll, settleOne, undoAll } from "./settle";
  import type { Checking, ImportView } from "./view.svelte";
  import { checkTitle, n, plural } from "./words";

  const { flow, plan, view, typeWords }: { flow: ImportFlow; plan: ImportPlan; view: ImportView; typeWords: string } = $props();
  const checks = new Checks(untrack(() => flow));
  let root: HTMLElement;
  /** A card is being settled: the lists wait to be read until the next is known. */
  let settling = $state(false);

  $effect(() => {
    const { version } = plan;
    if (!settling) untrack(() => checks.readFor !== version && void checks.read(plan).then(choose));
  });
  onDestroy(() => checks.cancel());

  const lists = $derived(checks.lists ?? []);
  const isHere = (one: { key: string }) => one.key === view.checking?.key;
  const list = $derived(lists.find((l) => l.notes.some(isHere)));
  const note = $derived(list?.notes.find(isHere));
  const type = $derived(plan.types.find((t) => t.id === list?.group.type));
  const names = $derived(type?.fields.map((f) => f.name) ?? plan.columns?.names ?? []);
  /** Two groups that lack the same are told apart by their types. */
  const isTwice = (one: Listed) => lists.some((other) => other !== one && checkTitle(other.group.why) === checkTitle(one.group.why));

  const nameOf = (one: ImportNote) => one.front || one.fields.find((f) => f.text !== "")?.text || "A card with nothing in it";
  const at = (one: Listed, i: number): Checking | null => {
    const found = one.notes[i];
    return found === undefined ? null : { key: found.key, path: found.path, group: { type: one.group.type, why: one.group.why }, at: i };
  };

  /** With no card chosen, or one no longer listed, the first still to settle. */
  async function choose() {
    if (lists.length === 0) return;
    if (view.checking !== null && note !== undefined) return;
    const first = lists[0];
    const found = view.checking === null ? null : await checks.find(view.checking, plan);
    view.checking = found ?? (await checks.after(null, plan)) ?? (first === undefined ? null : at(first, 0));
    if (list === undefined) await reach(view.checking);
  }

  /** Lists as many of a card's group as it takes to show it. */
  async function reach(wanted: Checking | null) {
    const group = plan.checks.find((g) => wanted !== null && groupId(g) === groupId(wanted.group));
    const shown = lists.find((l) => group !== undefined && groupId(l.group) === groupId(group));
    if (wanted !== null && group !== undefined && wanted.at >= (shown?.notes.length ?? 0)) await checks.more({ group, notes: shown?.notes ?? [] }, plan, wanted.at);
    else await checks.read(plan);
  }

  const toHeading = async () => {
    await tick();
    root.querySelector<HTMLElement>("[data-section=check-card] h3")?.focus({ preventScroll: true });
    if (root.closest(".app.wide") === null) root.closest("[data-page]")?.scrollTo(0, 0);
    root.querySelector("[data-check-row][aria-current]")?.scrollIntoView({ block: "nearest" });
  };

  async function open(one: Checking) {
    view.settled = null;
    view.checking = one;
    view.isCardOpen = true;
    if (root.closest(".app.wide") === null) await toHeading();
  }

  async function toList() {
    view.isCardOpen = false;
    view.settled = null;
    await tick();
    root.querySelector<HTMLElement>("[data-check-row][aria-current]")?.focus();
  }

  /** Makes a choice about the card open; `true` once planned. */
  async function change(by: (choices: Choices) => Choices): Promise<boolean> {
    settling = true;
    await flow.choose(by);
    return flow.problem === "" && !flow.planning;
  }

  async function settle(choice: SettleChoice, all: boolean) {
    const from = view.checking;
    if (from === null || note === undefined || list === undefined) return;
    const before = flow.choices;
    const { asks } = list.group;
    const name = nameOf(note);
    const how = choice === "out" ? "left out" : "kept";
    const ref = { path: note.path, card: note.key };
    const ok = await change((c) => (all ? settleAll(c, type, from.group, choice) : settleOne(c, ref, from.group, choice)));
    if (!ok) {
      settling = false;
      return;
    }
    const now = flow.plan?.checks.find((g) => groupId(g) === groupId(from.group));
    const many = asks - (now?.asks ?? 0);
    const next = flow.plan === null ? null : await checks.after(from, flow.plan).catch(() => null);
    await reach(next ?? from);
    if (next === null) view.isCardOpen = false;
    else view.checking = next;
    settling = false;
    view.settled = { words: `${all ? plural(many, "card") : name} ${how}`, before, card: from };
    if (next !== null || root.closest(".app.wide") !== null) await toHeading();
  }

  async function undo(all: boolean) {
    const from = view.checking;
    if (from === null || note === undefined) return;
    view.settled = null;
    const ref = { path: note.path, card: note.key };
    await change((c) => (all ? undoAll(c, type, from.group) : askAgain(c, ref, from.group)));
    await reach(from);
    settling = false;
    await toHeading();
  }
</script>

<div class="check" class:opened={view.isCardOpen} bind:this={root} data-check>
  {#if checks.failed}
    <p role="alert">These cards couldn't be read.</p>
  {:else if checks.lists !== null && lists.length === 0}
    <h3>Nothing to check</h3>
  {:else if checks.lists !== null}
    <nav aria-label="Cards to check">
      {#each lists as one (groupId(one.group))}
        <section data-check-group={groupId(one.group)}>
          <header>
            <h3>{checkTitle(one.group.why)}{#if isTwice(one)}<small dir="auto">{plan.types.find((t) => t.id === one.group.type)?.name}</small>{/if}</h3>
            <Count count={one.group.asks} done="All settled" />
          </header>
          {#each one.notes as card, i (card.key)}
            <button type="button" aria-current={isHere(card) ? "true" : undefined} onclick={() => void open(at(one, i) as Checking)} data-check-row={card.key}>
              <span dir="auto">{nameOf(card)}</span>
              {#if card.check?.stands === "kept"}<small class="kept"><Icon name="tick" />Kept</small>{:else if card.check?.stands === "left"}<small>Left out</small>{:else}<i><Icon name="chevron" /></i>{/if}
            </button>
          {/each}
          {#if checks.next(one) > 0}<button type="button" class="more" onclick={() => void checks.more(one, plan)} data-check-more>Show {n(checks.next(one))} more</button>{/if}
        </section>
      {/each}
    </nav>
    <div class="side">
      <button type="button" class="back" onclick={() => void toList()} data-check-list><Icon name="back" />To check</button>
      {#if note && list}
        {#key note.key}<CheckCard {flow} {note} {list} {type} {typeWords} {names} behind={settling || flow.planning || checks.readFor !== plan.version} onsettle={(choice, all) => void settle(choice, all)} onundo={(all) => void undo(all)} />{/key}
      {/if}
    </div>
  {/if}
</div>

<style>
  .check {
    display: grid;
    grid-template-columns: 19rem minmax(0, 1fr);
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

  .more {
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
