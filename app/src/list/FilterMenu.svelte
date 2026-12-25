<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The one Filter menu (decision 178): each kind of filter a line saying
     what it is set to, opened by pressing it. -->
<script lang="ts">
  import type { CardState } from "../core/api";
  import { KINDS } from "../editor/draft";
  import Icon from "../nav/Icon.svelte";
  import Popover from "../nav/Popover.svelte";
  import { CARD_KINDS, chosen, FILTER_NAMES, leaveOut, narrow, setting, STATES, type CardFilter, type FilterKind } from "./filter";
  import type { FilterDeck } from "./filter-decks";
  import StateMark from "./StateMark.svelte";
  import { STATE_NAMES } from "./states";
  import Ticks from "./Ticks.svelte";

  interface Props {
    filter: CardFilter;
    onfilter: (filter: CardFilter) => void;
    /** The decks to choose from; none where the list holds one deck's cards. */
    decks: readonly FilterDeck[];
    deckName: (id: string) => string | undefined;
    /** Reads the tags on the cards here. */
    readTags: () => Promise<string[]>;
    /** The library's change count: tags are read again with each change while the menu is open. */
    changes: number;
  }

  const { filter, onfilter, decks, deckName, readTags, changes }: Props = $props();
  let open = $state(false);
  /** The line open, one at a time. */
  let line = $state<FilterKind | null>("states");
  let tags = $state.raw<readonly string[]>([]);
  let reads = 0;

  $effect(() => {
    void changes;
    if (!open) return;
    const read = ++reads;
    readTags().then(
      (found) => {
        if (read === reads) tags = found;
      },
      // The menu goes without: the list below says what it can't read.
      () => undefined,
    );
  });

  /** A tag chosen that no card has now stays listed, to be unticked. */
  const tagLines = $derived([...tags, ...(filter.tags ?? []).filter((t) => !tags.includes(t))].map((t) => ({ id: t, name: t })));
  const lines = $derived(FILTER_NAMES.filter(([kind]) => (kind !== "decks" || decks.length > 0) && (kind !== "tags" || tagLines.length > 0)));
  const set = $derived(chosen(filter));
  const stateLines = STATES.map((s) => ({ id: s, name: STATE_NAMES[s] }));
  const kindLines = KINDS.map(({ kind, name }) => ({ id: kind, name }));
  const byDeck = $derived(new Map(decks.map((d) => [d.id, d])));
  const id = $props.id();
</script>

<Popover label="Filter cards" icon="filter" word="Filter" name="filter" count={set.length} bind:open>
  <div class="filters">
    {#each lines as [kind, name] (kind)}
      {@const on = line === kind}
      <div class="kind" data-filter={kind}>
        <button class="line" aria-expanded={on} aria-controls={on ? `${id}-${kind}` : undefined} onclick={() => (line = on ? null : kind)}>
          <span class="name">{name}</span>
          <span class="setting" class:set={set.includes(kind)} data-filter-setting>{setting(kind, filter, deckName)}</span>
          <span class="caret" class:on><Icon name="chevron" /></span>
        </button>
        {#if on}
          <div class="choices" id="{id}-{kind}" role="group" aria-label={name}>
            {#if kind === "states"}
              <Ticks lines={stateLines} find="Find" isOn={(s) => filter.states === null || filter.states.includes(s as CardState)} ontick={(s) => onfilter({ ...filter, states: leaveOut(filter.states, STATES, s as CardState) })}>
                {#snippet mark(s)}<StateMark state={s as CardState} />{/snippet}
              </Ticks>
            {:else if kind === "kinds"}
              <Ticks lines={kindLines} find="Find" isOn={(k) => filter.kinds === null || CARD_KINDS.some((c) => c === k && filter.kinds?.includes(c))} ontick={(k) => onfilter({ ...filter, kinds: leaveOut(filter.kinds, CARD_KINDS, CARD_KINDS.find((c) => c === k) ?? "basic") })} />
            {:else if kind === "decks"}
              <Ticks lines={decks} find="Find a deck" isOn={(d) => filter.decks?.includes(d) ?? false} ontick={(d, on) => onfilter({ ...filter, decks: narrow(filter.decks, byDeck.get(d)?.takes ?? [d], on) })} />
            {:else if kind === "tags"}
              <Ticks lines={tagLines} find="Find a tag" isOn={(t) => filter.tags?.includes(t) ?? false} ontick={(t, on) => onfilter({ ...filter, tags: narrow(filter.tags, [t], on) })} />
            {:else if kind === "forgotten"}
              <Ticks lines={[{ id: "forgotten", name: "Only cards forgotten 4 times or more" }]} find="Find" isOn={() => filter.forgotten} ontick={(_, on) => onfilter({ ...filter, forgotten: on })} />
            {:else}
              {#each [["shown", "Shown"], ["out", "Left out"], ["only", "Only suspended cards"]] as const as [value, words] (value)}
                <label class="radio"><input type="radio" name="{id}-suspended" checked={filter.suspended === value} onchange={() => onfilter({ ...filter, suspended: value })} />{words}</label>
              {/each}
            {/if}
          </div>
        {/if}
      </div>
    {/each}
  </div>
</Popover>

<style>
  .filters {
    display: grid;
    width: 18.5rem;
    max-width: 100%;
  }

  .kind + .kind {
    box-shadow: inset 0 1px 0 var(--rule);
  }

  .line {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    width: 100%;
    min-height: 2.5rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: calc(var(--radius) - 2px);
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
    text-align: start;
    cursor: pointer;
  }

  .line:hover {
    background: var(--select);
  }

  :global(.app:not(.wide)) .line {
    min-height: 2.75rem;
  }

  .name {
    flex: none;
    font-weight: 600;
  }

  .setting {
    flex: 1;
    overflow: hidden;
    color: var(--muted);
    font-size: 0.8125rem;
    text-align: end;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .setting.set {
    color: var(--ink);
    font-weight: 500;
  }

  .caret {
    display: inline-flex;
    flex: none;
    color: var(--muted);
  }

  .caret.on {
    transform: rotate(90deg);
  }

  .caret :global(.icon) {
    width: 0.9375rem;
    height: 0.9375rem;
  }

  .choices {
    padding-bottom: 0.375rem;
  }

  .radio {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.375rem;
    padding: 0 0.75rem;
    border-radius: calc(var(--radius) - 2px);
    font-size: 0.875rem;
    cursor: pointer;
  }

  :global(.app:not(.wide)) .radio {
    min-height: 2.75rem;
  }

  .radio:hover {
    background: var(--select);
  }

  .radio input {
    display: grid;
    flex: none;
    place-content: center;
    width: 1.125rem;
    height: 1.125rem;
    margin: 0;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1.5px var(--line);
    appearance: none;
    cursor: pointer;
  }

  .radio input:checked {
    box-shadow: inset 0 0 0 5px var(--action);
  }
</style>
