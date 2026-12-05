<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";
  import Rows, { type Row } from "./Rows.svelte";
  import { deckRows } from "./rows";

  const { router, library } = useApp();
  const due = $derived(library.decks.reduce((sum, d) => sum + d.due, 0));
  const rows: Row[] = $derived(deckRows(library.decks, router));
</script>

<PageHead title="Home" sub={due > 0 ? `${due.toLocaleString("en-AU")} cards due` : "Nothing due"} />
<Rows {rows} kind="deck" />
