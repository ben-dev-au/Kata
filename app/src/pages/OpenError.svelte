<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import type { OpenFailure } from "../core/api";
  import { causeOf } from "./open-error-causes";
  import StartAgain from "./StartAgain.svelte";

  interface Props {
    reason: OpenFailure;
    folder: string;
    /** The web demo's way back to the sample decks, when this tab may use it. */
    startAgain?: (() => Promise<void>) | undefined;
  }

  const { reason, folder, startAgain }: Props = $props();

  // A start again that failed may have emptied the library, or not.
  let tried = $state(false);
  // Not when another tab has it (it can't), nor over a newer page's library.
  const offered = $derived(startAgain && reason !== "locked" && reason !== "newer" ? startAgain : undefined);
</script>

<main class="open-error" data-open-error={reason}>
  <h1>Kata can't open your library</h1>
  <p data-cause>{causeOf(reason, import.meta.env.MODE === "demo")}</p>
  {#if !tried}
    <p>Nothing has been changed or deleted.</p>
  {/if}
  {#if folder}
    <p>Your library is in <code data-folder>{folder}</code></p>
  {/if}
  {#if offered}
    <p>Start again empties the demo's library and brings back the sample decks.</p>
    <StartAgain startAgain={offered} onfailed={() => (tried = true)} />
  {/if}
</main>

<style>
  /* The shell's page margins, since this screen stands in for the shell. */
  .open-error {
    min-height: 100dvh;
    box-sizing: border-box;
    padding: calc(env(safe-area-inset-top) + 1.25rem) 1.125rem 1.5rem;
    background: var(--bg);
    color: var(--ink);
  }

  h1 {
    margin: 0 0 1rem;
    font-size: 1.75rem;
    line-height: 1.2;
  }

  p {
    max-width: 40rem;
  }

  code {
    font-family: var(--font-mono);
    overflow-wrap: anywhere;
  }

  @media (min-width: 760px) {
    .open-error {
      padding: 2.125rem 2.75rem 2.75rem;
    }

    h1 {
      font-size: 2.125rem;
    }
  }
</style>
