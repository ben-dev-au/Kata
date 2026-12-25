<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What a list is sorted by: a key from a menu grouped by what its values
     are, and the way round, said in the key's own words. -->
<script lang="ts" generics="K extends string">
  import Icon, { type IconName } from "./Icon.svelte";
  import Menu from "./Menu.svelte";

  interface Choice {
    key: K;
    label: string;
    icon: IconName;
  }

  interface Props {
    /** The bar's name, read out: "Sort decks". */
    label: string;
    groups: readonly { head: string; keys: readonly Choice[] }[];
    chosen: K;
    /** The way round now, the other, and whether the least comes first; none for an order with one way. */
    way: { now: string; other: string; rising: boolean } | null;
    onkey: (key: K) => void;
    onturn: () => void;
  }

  const { label, groups, chosen, way, onkey, onturn }: Props = $props();
  const current = $derived(groups.flatMap((g) => g.keys).find((k) => k.key === chosen));
</script>

<div class="sort" role="group" aria-label={label}>
  <span class="field" class:whole={way === null}>
    <Menu label="Sort by {current?.label ?? ''}" icon="chevron" items={menu}>
      {#snippet trigger()}
        {#if current}<span class="muted">Sort by</span><Icon name={current.icon} /><b data-sort-key>{current.label}</b>{/if}<span class="caret"><Icon name="chevron" /></span>
      {/snippet}
    </Menu>
  </span>
  {#if way}
    <button class="way" data-sort-way aria-label="{way.now}. Switch to {way.other.toLowerCase()}" title="Switch to {way.other.toLowerCase()}" onclick={onturn}>
      <Icon name={way.rising ? "up" : "down"} />{way.now}
    </button>
  {/if}
</div>

{#snippet menu(hide: (refocus: boolean) => void)}
  {#each groups as { head, keys } (head)}
    <p class="group" aria-hidden="true">{head}</p>
    {#each keys as { key, label, icon } (key)}
      <button
        role="menuitemradio"
        aria-checked={chosen === key}
        data-sort-option={key}
        onclick={() => {
          hide(true);
          if (chosen !== key) onkey(key);
        }}><Icon name={icon} /><span>{label}</span>{#if chosen === key}<span class="on"><Icon name="tick" /></span>{/if}</button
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

  /* An order with one way round has the bar to itself. */
  .field.whole {
    border-radius: 999px;
  }

  /* The key's button fills its half, so the words sit level with the way's
     and a press anywhere in it opens the menu. */
  .field :global(.wrap) {
    display: flex;
    border-radius: inherit;
  }

  .field :global(.plain) {
    padding: 0 0.625rem 0 0.75rem;
    border-radius: inherit;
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
