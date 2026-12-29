<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What of a file doesn't come in: how many cards for each reason, then
     each file by its kind and name. -->
<script lang="ts">
  import type { NotKept, SkipWhy } from "../core/api";
  import { FILE_WORDS, n, SKIP_WORDS } from "./words";

  interface Props {
    skipped: readonly { why: SkipWhy; count: number }[];
    notKept: readonly NotKept[];
    /** Parts of cards left behind, already in words. */
    parts?: readonly { words: string; count: number }[];
  }

  const { skipped, notKept, parts = [] }: Props = $props();
  /** Each reason once, with all it kept out, whatever types they are of. */
  const reasons = $derived([...new Set(skipped.map((s) => s.why))].map((why) => ({ why, count: skipped.reduce((sum, s) => (s.why === why ? sum + s.count : sum), 0) })));
</script>

<ul>
  {#each reasons as { why, count } (why)}<li data-skipped={why}><span>{SKIP_WORDS[why]}</span><b>{n(count)}</b></li>{/each}
  {#each parts as part (part.words)}<li><span>{part.words}</span><b>{n(part.count)}</b></li>{/each}
  {#each notKept as item, i (i)}<li><span>{FILE_WORDS[item.why]}: <span dir="auto">{item.name}</span></span></li>{/each}
</ul>

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.375rem 0;
    line-height: 1.45;
  }

  li + li {
    border-top: 1px solid var(--rule);
  }

  li > span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  b {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
</style>
