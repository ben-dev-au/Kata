<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A list of things to open: decks or collections. -->
<script lang="ts" module>
  export interface Row {
    readonly key: string;
    readonly label: string;
    readonly detail: string;
    /** Open it; `from` is the row pressed, for focus to return to. */
    readonly open: (from: HTMLElement) => void;
  }
</script>

<script lang="ts">
  import Icon from "../nav/Icon.svelte";

  interface Props {
    rows: readonly Row[];
    /** Marks each row `data-deck` or `data-collection` with its key. */
    kind: "deck" | "collection";
  }

  const { rows, kind }: Props = $props();
</script>

<ul class="rows">
  {#each rows as row (row.key)}
    <li>
      <button class="row" {...{ [`data-${kind}`]: row.key }} onclick={(e) => row.open(e.currentTarget)}>
        <span class="label" data-name>{row.label}</span>
        <span class="detail">{row.detail}</span>
        <Icon name="chevron" />
      </button>
    </li>
  {/each}
</ul>

<style>
  .rows {
    display: grid;
    gap: 0.5rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.25rem 0.75rem;
    width: 100%;
    min-height: 3.5rem;
    padding: 0.75rem 0.75rem 0.75rem 1rem;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    text-align: start;
    cursor: pointer;
  }

  .label {
    flex: 1 1 8rem;
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .detail {
    color: var(--muted);
    font-size: 0.875rem;
    font-variant-numeric: tabular-nums;
  }

  .row :global(.icon) {
    color: var(--muted);
  }
</style>
