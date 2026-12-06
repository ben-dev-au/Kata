<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";
  import Rows, { type Row } from "./Rows.svelte";

  const { router, library } = useApp();

  /** `none` stands for the decks in no collection. */
  const rows: Row[] = $derived([
    ...library.collections.map((c) => ({ key: c.id, label: c.name, decks: library.decksIn(c.id).length })),
    ...(library.decksIn(null).length > 0 ? [{ key: "none", label: "No collection", decks: library.decksIn(null).length }] : []),
  ].map(({ key, label, decks }) => ({
    key,
    label,
    detail: decks === 1 ? "1 deck" : `${decks} decks`,
    open: (from: HTMLElement) => router.push("collection", { id: key }, from),
  })));
</script>

<PageHead title="Browse" />
<label class="search">
  <Icon name="search" />
  <input type="search" placeholder="Search cards" aria-label="Search cards" />
</label>
<h2 class="section">Collections</h2>
<Rows {rows} kind="collection" />

<style>
  .search {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.625rem;
    margin-bottom: 1.5rem;
    padding: 0 0.875rem;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--muted);
  }

  /* The pill shows the field's focus, as the base style shows every control's. */
  .search:focus-within {
    outline: 2px solid var(--ink);
    outline-offset: 2px;
  }

  input {
    flex: 1;
    min-width: 0;
    min-height: 2.625rem;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 1rem;
  }

  input:focus-visible {
    outline: none;
  }

  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }
</style>
