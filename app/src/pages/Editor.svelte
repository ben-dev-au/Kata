<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The card editor as a page: new cards for a deck (`deck`), or one card
     to change (`id`). -->
<script lang="ts">
  import type { EditableCard } from "../core/api";
  import CardEditor from "../editor/CardEditor.svelte";
  import { useApp } from "../nav/context";
  import type { Params } from "../nav/router.svelte";
  import PageHead from "./PageHead.svelte";

  const { params }: { params: Params } = $props();
  const { library, router } = useApp();
  const id = (() => params["id"] ?? null)();
  const deck = (() => params["deck"] ?? "")();
  let card = $state.raw<EditableCard | null | undefined>(id === null ? null : undefined);
  let failed = $state(false);

  // The card is read once: the editor keeps it from then on.
  $effect(() => {
    if (id !== null) {
      library.core.cardForEdit(id).then(
        (read) => (card = read),
        () => (failed = true),
      );
    }
  });
</script>

{#if id === null}
  {#if library.deck(deck)}
    <PageHead title="New card" back />
    <CardEditor {deck} card={null} />
  {:else}
    <PageHead title="Deck not found" sub="It may have been deleted on another device." back />
  {/if}
{:else if failed}
  <PageHead title="Edit card" sub="Kata couldn't read this card. Go back and try again." back />
{:else if card === null}
  <PageHead title="Card not found" sub="It may have been deleted on another device." back />
{:else if card}
  <PageHead title="Edit card" back />
  <CardEditor deck={card.deck} {card} onreadded={() => router.back()} />
{:else}
  <PageHead title="Edit card" back />
{/if}
