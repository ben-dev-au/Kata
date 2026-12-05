<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";
  import Rows from "./Rows.svelte";
  import { deckRows } from "./rows";

  const { params }: { params: Params } = $props();
  const { router, library } = useApp();
  const id = $derived(params["id"] ?? "none");
  const name = $derived(id === "none" ? "No collection" : (library.collection(id)?.name ?? "Collection"));
  const decks = $derived(library.decksIn(id === "none" ? null : id));
</script>

<PageHead title={name} sub={decks.length === 1 ? "1 deck" : `${decks.length} decks`} back />
<Rows rows={deckRows(decks, router)} kind="deck" />
