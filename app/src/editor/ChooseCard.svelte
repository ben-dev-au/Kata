<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Card type and deck, for one card or many. -->
<script lang="ts">
  import type { CardKind } from "../core/api";
  import { useApp } from "../nav/context";
  import { KINDS } from "./draft";

  interface Props {
    kind: CardKind;
    deck: string;
    /** For cards written as rows of text, which a picture card can't be. */
    rows?: boolean;
    onkind: (kind: CardKind) => void;
    ondeck: (deck: string) => void;
  }

  const { kind, deck, rows = false, onkind, ondeck }: Props = $props();
  const { library } = useApp();
  /** A picture card can't be made where no files are kept (the web demo); one that is one stays one. */
  const kinds = $derived(KINDS.filter((k) => k.kind !== "picture" || (!rows && (kind === "picture" || library.core.capabilities.files))));
  /** What was chosen may be asked about first, or turned down: the list says what the card is. */
  function chosen(list: HTMLSelectElement) {
    onkind(list.value as CardKind);
    list.value = kind;
  }

  // In the core's order, as Home lists them.
  const decks = $derived(library.decks);
</script>

<label class="pick"
  ><span>Card type</span>
  <select value={kind} onchange={(e) => chosen(e.currentTarget)}>
    {#each kinds as k (k.kind)}<option value={k.kind}>{k.name}</option>{/each}
  </select></label
>
<label class="pick"
  ><span>Deck</span>
  <select value={deck} onchange={(e) => ondeck(e.currentTarget.value)}>
    {#each decks as d (d.id)}<option value={d.id}>{d.name}</option>{/each}
  </select></label
>

<style>
  .pick {
    display: grid;
    gap: 0.25rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  select {
    min-height: 2.25rem;
    padding: 0 0.625rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
    font-weight: 500;
  }
</style>
