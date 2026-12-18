<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import type { OpenFailure } from "../core/api";
  import StartAgain from "./StartAgain.svelte";

  interface Props {
    reason: OpenFailure;
    folder: string;
    /** The web demo's way back to the sample decks, when this tab may use it. */
    startAgain?: (() => Promise<void>) | undefined;
  }

  const { reason, folder, startAgain }: Props = $props();

  const CAUSES: Record<OpenFailure, string> = {
    newer: "This library was saved by a newer version of Kata. Update Kata to open it.",
    locked:
      import.meta.env.MODE === "demo"
        ? "The demo is open in another tab. Close that tab, then reload this one."
        : "Another copy of Kata has this library open. Close it, then open Kata again.",
    damaged: "This library file is damaged, so Kata can't read it.",
    disk: "Kata couldn't read or write its folder. Check the disk has free space and Kata may use the folder.",
    unknown: "Kata hit a problem reading your library. Close Kata and open it again. If it happens again, the library may be damaged.",
  };
</script>

<main class="open-error" data-open-error={reason}>
  <h1>Kata can't open your library</h1>
  <p data-cause>{CAUSES[reason]}</p>
  <p>Nothing has been changed or deleted.</p>
  {#if folder}
    <p>Your library is in <code data-folder>{folder}</code></p>
  {/if}
  {#if startAgain && reason !== "locked"}
    <p>Start again empties the demo's library and brings back the sample decks.</p>
    <StartAgain {startAgain} />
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
