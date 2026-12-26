<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A sheet's or text's columns, with a few of its rows: what each holds. -->
<script lang="ts">
  import type { ColumnRole, ImportPlan } from "../core/api";
  import { ROLE_WORDS } from "./words";

  const { columns, onrole }: { columns: NonNullable<ImportPlan["columns"]>; onrole: (column: number, role: ColumnRole) => void } = $props();
  const id = $props.id();
</script>

<section aria-labelledby="{id}-cols" data-columns>
  <h2 id="{id}-cols">What each column holds</h2>
  <div class="table" role="group" aria-labelledby="{id}-cols">
    {#each columns.names as name, i (i)}
      <label class="col">
        <span dir="auto">{name}</span>
        <select value={columns.roles[i] ?? "skip"} onchange={(e) => onrole(i, e.currentTarget.value as ColumnRole)} data-role={i}>
          {#each Object.entries(ROLE_WORDS) as [role, words] (role)}
            <option value={role}>{words}</option>
          {/each}
        </select>
        {#each columns.sample as row, r (r)}
          <small dir="auto">{row[i] ?? ""}</small>
        {/each}
      </label>
    {/each}
  </div>
</section>

<style>
  section {
    padding: 1.125rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  h2 {
    margin: 0 0 0.5rem;
    font-size: 1.0625rem;
    font-weight: 700;
  }

  .table {
    display: flex;
    gap: 0.75rem;
    overflow-x: auto;
  }

  .col {
    display: grid;
    align-content: start;
    gap: 0.25rem;
    min-width: 9rem;
  }

  small {
    overflow: hidden;
    color: var(--muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  select {
    min-height: 2.25rem;
    border: 1px solid var(--line);
    border-radius: calc(var(--radius) / 2);
    background: var(--bg);
    color: var(--ink);
    font: inherit;
  }

  :global(.app:not(.wide)) select {
    min-height: 2.75rem;
  }
</style>
