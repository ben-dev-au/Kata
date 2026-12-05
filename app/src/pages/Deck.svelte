<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";

  const { params }: { params: Params } = $props();
  const { library } = useApp();
  const deck = $derived(library.deck(params["id"] ?? ""));
  const count = (n: number) => n.toLocaleString("en-AU");
</script>

{#if deck}
  <PageHead title={deck.name} sub={`${count(deck.total)} cards, ${count(deck.due)} due, ${count(deck.new)} new`} back />
{:else}
  <PageHead title="Deck not found" sub="It may have been deleted on another device." back />
{/if}
