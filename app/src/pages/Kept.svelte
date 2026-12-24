<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Archived or Recently deleted (decisions 113 and 122): each thing kept,
     what it holds, and Restore. Restoring takes it off the list; a restore
     that fails says so on its row. -->
<script lang="ts" module>
  export interface KeptRow {
    readonly key: string;
    readonly name: string;
    readonly detail: string;
    readonly restore: () => Promise<void>;
  }
</script>

<script lang="ts">
  import { tick } from "svelte";
  import { focusIfLost, pageTitle } from "../nav/stray-focus";

  interface Props {
    rows: readonly KeptRow[];
    /** Said when there is nothing kept. */
    empty: string;
  }

  const { rows, empty }: Props = $props();
  let failed = $state<string | null>(null);
  let busy = $state<string | null>(null);

  async function restore(row: KeptRow, index: number) {
    if (busy !== null) return;
    busy = row.key;
    failed = null;
    // The row that takes its place: by key, as the list may not have dropped it yet.
    const after = rows[index + 1]?.key ?? rows[index - 1]?.key ?? null;
    try {
      await row.restore();
    } catch {
      failed = row.key;
      return;
    } finally {
      busy = null;
    }
    // Once the buttons are enabled again: on to the next row's Restore, or the
    // title, if focus was lost or is still on the row restored, about to go.
    await tick();
    const next = after === null ? null : document.querySelector<HTMLElement>(`[data-kept-row="${CSS.escape(after)}"] [data-restore]`);
    const restored = document.querySelector(`[data-kept-row="${CSS.escape(row.key)}"]`);
    const on = document.activeElement;
    if (restored !== null && on !== null && restored.contains(on)) (next ?? pageTitle())?.focus();
    else focusIfLost(next ?? pageTitle());
  }
</script>

{#if rows.length === 0}
  <p class="empty">{empty}</p>
{:else}
  <ul class="rows" data-kept>
    {#each rows as row, i (row.key)}
      <li class="row" data-kept-row={row.key}>
        <span class="what">
          <span class="name" dir="auto" data-name>{row.name}</span>
          <span class="detail" id="kept-{row.key}">{row.detail}</span>
          {#if failed === row.key}<span class="problem" role="alert">Kata couldn't restore it. Try again.</span>{/if}
        </span>
        <button class="restore" data-restore disabled={busy !== null} aria-label="Restore {row.name}" aria-describedby="kept-{row.key}" onclick={() => restore(row, i)}>Restore</button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .rows {
    display: grid;
    margin: 0;
    padding: 0;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    list-style: none;
    overflow: hidden;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    min-height: 3.5rem;
    padding: 0.5rem 0.75rem 0.5rem 1rem;
    box-shadow: inset 0 -1px 0 var(--rule);
  }

  .row:last-child {
    box-shadow: none;
  }

  .what {
    display: grid;
    gap: 0.125rem;
    min-width: 0;
  }

  .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .detail {
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .problem {
    color: var(--danger);
    font-size: 0.8125rem;
  }

  .restore {
    flex: none;
    min-height: 2.75rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    font-size: 0.875rem;
    cursor: pointer;
  }

  .restore:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .empty {
    margin: 0;
    padding: var(--space-pad);
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
