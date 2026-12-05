<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";
  import Rows, { type Row } from "./Rows.svelte";
  import { deckRows } from "./rows";

  const { router, library, review } = useApp();
  const due = $derived(library.decks.reduce((sum, d) => sum + d.due, 0));
  const rows: Row[] = $derived(deckRows(library.decks, router));
</script>

<PageHead title="Home" sub={due > 0 ? `${due.toLocaleString("en-AU")} cards due` : "Nothing due"} />
{#if due > 0}
  <button class="review" data-review-open onclick={(e) => review.open(e.currentTarget)}>Review</button>
{/if}
<Rows {rows} kind="deck" />

<style>
  .review {
    min-height: 3rem;
    margin-bottom: 1.25rem;
    padding: 0 1.25rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font-weight: 600;
    font-size: 0.96875rem;
    cursor: pointer;
  }
</style>
