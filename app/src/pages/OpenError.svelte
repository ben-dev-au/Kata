<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import type { OpenFailure } from "../core/api";

  interface Props {
    reason: OpenFailure;
    folder: string;
  }

  const { reason, folder }: Props = $props();

  const CAUSES: Record<OpenFailure, string> = {
    newer: "This library was saved by a newer version of Kata. Update Kata to open it.",
    locked: "Another copy of Kata has this library open. Close it, then open Kata again.",
    damaged: "This library file is damaged, so Kata can't read it.",
    disk: "Kata couldn't read or write its folder. Check the disk has free space and Kata may use the folder.",
  };
</script>

<main class="open-error" data-open-error={reason}>
  <h1>Kata can't open your library</h1>
  <p data-cause>{CAUSES[reason]}</p>
  <p>Nothing has been changed or deleted.</p>
  {#if folder}
    <p>Your library is in <code data-folder>{folder}</code></p>
  {/if}
</main>
