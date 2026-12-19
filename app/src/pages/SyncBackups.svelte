<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Sync and backups, opened from You: how sync stands, Rewind, the daily
     backups and the libraries restored from them, export, and images no
     card uses. -->
<script lang="ts">
  import { useApp } from "../nav/context";
  import type { Params } from "../nav/router.svelte";
  import Backups from "../sync/Backups.svelte";
  import RewindList from "../sync/RewindList.svelte";
  import Status from "../sync/Status.svelte";
  import Unused from "../sync/Unused.svelte";
  import PageHead from "./PageHead.svelte";

  // Every opened page is given its params; this one needs none.
  // eslint-disable-next-line @typescript-eslint/no-unused-vars -- the prop is declared, not used
  const { params: _params }: { params: Params } = $props();
  const { library } = useApp();
  /** Counts the times the backups may be another folder's. */
  let folders = $state(0);
  let saved = $state<string | null>(null);
  let exporting = $state(false);
  let problem = $state(false);

  async function exportLibrary() {
    if (exporting) return;
    exporting = true;
    saved = null;
    problem = false;
    try {
      saved = await library.core.exportLibrary();
    } catch {
      problem = true;
    } finally {
      exporting = false;
    }
  }
</script>

<PageHead title="Sync and backups" back />
<div class="sections">
  <Status onfolder={() => (folders += 1)} />
  <RewindList />
  <Backups {folders} />
  <section aria-labelledby="export-heading">
    <h2 id="export-heading" class="section">Export</h2>
    <div class="row">
      <p>Every card, deck and answer in one file, in an open format any program can read.</p>
      <button class="pill" disabled={exporting} onclick={exportLibrary}>Export</button>
    </div>
    {#if saved !== null}<p class="note" role="status" data-export-result>Saved as {saved}.</p>{/if}
    {#if problem}<p class="note problem" role="alert">Kata couldn't export the library. Check there's room where you saved it, and try again.</p>{/if}
  </section>
  <Unused />
</div>

<style>
  .sections {
    display: grid;
    gap: 1.75rem;
    max-width: 40rem;
  }

  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  p {
    margin: 0;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 0.75rem;
    min-height: 3.5rem;
    padding: 0.5rem 0.75rem 0.5rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: 0.875rem;
  }

  .row p {
    flex: 1 1 14rem;
  }

  .note {
    margin-top: 0.375rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .problem {
    color: var(--danger);
  }
</style>
