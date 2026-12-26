<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The way back for a row with a choice of its own: to what the nearest
     row above it chose, or to what the file has. -->
<script lang="ts" generics="K extends 'collection' | 'kind' | 'text'">
  import type { RowChoice } from "../core/api";
  import { set, setAbove, setOn, type RowRef } from "./choices";
  import type { ImportFlow } from "./flow.svelte";
  import Option from "./Option.svelte";

  interface Props {
    flow: ImportFlow;
    row: RowRef;
    column: K;
    words: (value: NonNullable<RowChoice[K]>) => string;
    /** What to say when no row above chose. */
    otherwise: string;
    done: () => void;
  }

  const { flow, row, column, words, otherwise, done }: Props = $props();
  const above = $derived(setAbove(flow.choices, row, column));

  function follow() {
    void flow.choose((choices) => set(choices, row, column, undefined));
    done();
  }
</script>

{#if setOn(flow.choices, row)[column] !== undefined}
  <Option name="follow" icon="up" apart words={above ? `Follow ${above.ref.path.at(-1) ?? "Everything"}: ${words(above.value)}` : otherwise} onpick={follow} />
{/if}
