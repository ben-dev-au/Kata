<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How Home sorts decks (decision 120): a key from a menu grouped by what
     its values are, and the way round, said in the key's own words. -->
<script lang="ts">
  import Icon, { type IconName } from "../nav/Icon.svelte";
  import Menu from "../nav/Menu.svelte";
  import { SORT_KEYS, type SortChoice, type SortKey, type SortKind } from "./sort";

  interface Props {
    choice: SortChoice;
    onchange: (choice: SortChoice) => void;
  }

  const { choice, onchange }: Props = $props();
  const GROUPS: readonly (readonly [SortKind, string])[] = [
    ["count", "Counts"],
    ["share", "Progress"],
    ["date", "Dates"],
    ["text", "Name"],
  ];
  const KIND_ICON: Record<SortKind, IconName> = { count: "count", share: "share", date: "date", text: "text" };
  const keys = Object.entries(SORT_KEYS) as [SortKey, (typeof SORT_KEYS)[SortKey]][];
  const info = $derived(SORT_KEYS[choice.key]);
  const now = $derived(info.ways[choice.way === "usual" ? 0 : 1]);
  const other = $derived(info.ways[choice.way === "usual" ? 1 : 0]);
  const rising = $derived(info.rising === (choice.way === "usual"));
</script>

<div class="sort" role="group" aria-label="Sort decks">
  <span class="field">
    <Menu label="Sort by {info.label}" icon="chevron" items={menu}>
      {#snippet trigger()}
        <span class="muted">Sort by</span><Icon name={KIND_ICON[info.kind]} /><b data-sort-key>{info.label}</b><span class="caret"><Icon name="chevron" /></span>
      {/snippet}
    </Menu>
  </span>
  <button class="way" data-sort-way aria-label="{now}. Switch to {other.toLowerCase()}" title="Switch to {other.toLowerCase()}" onclick={() => onchange({ key: choice.key, way: choice.way === "usual" ? "reversed" : "usual" })}>
    <Icon name={rising ? "up" : "down"} />{now}
  </button>
</div>

{#snippet menu(hide: (refocus: boolean) => void)}
  {#each GROUPS as [kind, head] (kind)}
    <p class="group" aria-hidden="true">{head}</p>
    {#each keys.filter(([, k]) => k.kind === kind) as [key, k] (key)}
      <button
        role="menuitemradio"
        aria-checked={choice.key === key}
        data-sort-option={key}
        onclick={() => {
          hide(true);
          if (choice.key !== key) onchange({ key, way: "usual" });
        }}><Icon name={KIND_ICON[kind]} /><span>{k.label}</span>{#if choice.key === key}<span class="on"><Icon name="tick" /></span>{/if}</button
      >
    {/each}
  {/each}
{/snippet}

<style>
  /* At large text sizes the way wraps under the key. */
  .sort {
    display: inline-flex;
    flex-wrap: wrap;
    max-width: 100%;
    align-items: stretch;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: 0.8125rem;
  }

  .field {
    display: inline-flex;
    min-height: 2.125rem;
    border-radius: 999px 0 0 999px;
  }

  /* The key's button fills its half, so the words sit level with the way's
     and a press anywhere in it opens the menu. */
  .field :global(.wrap) {
    display: flex;
  }

  .field :global(.plain) {
    padding: 0 0.625rem 0 0.75rem;
    border-radius: 999px 0 0 999px;
  }

  .field :global(.plain .icon),
  .way :global(.icon) {
    width: 0.9375rem;
    height: 0.9375rem;
  }

  .field :global(.plain .icon) {
    color: var(--muted);
  }

  .muted {
    color: var(--muted);
  }

  .caret {
    display: inline-flex;
    transform: rotate(90deg);
  }

  b {
    font-weight: 600;
  }

  .way {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    min-height: 2.125rem;
    padding: 0 0.75rem 0 0.5rem;
    border: 0;
    border-radius: 0 999px 999px 0;
    background: none;
    box-shadow: inset 1px 0 0 var(--rule);
    color: var(--ink);
    font: inherit;
    white-space: nowrap;
    cursor: pointer;
  }

  .field:hover,
  .way:hover {
    background: var(--select);
  }

  .group {
    margin: 0.375rem 0.75rem 0.125rem;
    color: var(--muted);
    font-size: 0.75rem;
  }

  [role="menuitemradio"] {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  [role="menuitemradio"] :global(.icon) {
    width: 1rem;
    height: 1rem;
    color: var(--muted);
  }

  .on {
    display: inline-flex;
    margin-inline-start: auto;
  }

  .on :global(.icon) {
    color: var(--ink);
  }

  /* On a phone the key's icon and name say it: "Sort by" goes to the name only. */
  :global(.app:not(.wide)) .muted {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
