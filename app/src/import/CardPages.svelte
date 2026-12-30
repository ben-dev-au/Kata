<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The cards of one deck in one of the import's tables, read a page at a
     time and again after each plan. How a row looks is the table's. -->
<script lang="ts" module>
  /** Cards shown at first, and added each time more are asked for. */
  export const PAGE = 50;
</script>

<script lang="ts" generics="T extends { readonly key: string }">
  import { flushSync, untrack, type Snippet } from "svelte";
  import { MAX_IMPORT_CARDS } from "../core/api";
  import type { ImportFlow } from "./flow.svelte";
  import { Latest } from "./latest";

  interface Props {
    flow: ImportFlow;
    /** Up to `count` of its cards, from the `from`th. */
    page: (from: number, count: number) => Promise<T[]>;
    /** Cards to show in the deck itself. */
    own: number;
    /** `behind` while the cards shown are from before the last plan. */
    row: Snippet<[card: T, behind: boolean]>;
    /** Below the cards: how many more there are to show, and what shows them; or that they couldn't be read. */
    rest: Snippet<[next: number, more: () => void, failed: boolean]>;
    /** More were asked for and are drawn, from this one: the button that asked may be gone. */
    onmore: (first: T) => void;
  }

  const { flow, page, own, row, rest, onmore }: Props = $props();
  let cards = $state.raw<readonly T[]>([]);
  let most = $state(PAGE);
  let failed = $state(false);
  /** The plan the cards shown were read after. */
  let readFor = $state<number>();
  const latest = new Latest();
  /** How many showed when more were asked for. */
  let asked: number | null = null;

  async function read(count: number): Promise<T[]> {
    const starts = Array.from({ length: Math.ceil(count / MAX_IMPORT_CARDS) }, (_, i) => i * MAX_IMPORT_CARDS);
    return (await Promise.all(starts.map((from) => page(from, Math.min(MAX_IMPORT_CARDS, count - from))))).flat();
  }

  $effect(() => {
    const version = flow.plan?.version;
    const count = Math.min(most, own);
    untrack(() => {
      latest.run(
        read(count),
        (found) => {
          cards = found;
          readFor = version;
          failed = false;
          const first = asked === null ? undefined : found[asked];
          asked = null;
          if (first === undefined) return;
          flushSync();
          onmore(first);
        },
        () => {
          failed = true;
          asked = null;
        },
      );
    });
    return () => latest.cancel();
  });

  const left = $derived(own - cards.length);

  function more() {
    asked = cards.length;
    most = cards.length + PAGE * 2;
  }
</script>

{#each cards as card (card.key)}{@render row(card, readFor !== flow.plan?.version)}{/each}
{#if failed}
  {@render rest(0, () => undefined, true)}
{:else if cards.length > 0 && left > 0}
  {@render rest(Math.min(PAGE * 2, left), more, false)}
{/if}
