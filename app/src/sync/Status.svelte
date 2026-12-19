<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How sync stands, in words (decision 41): the folder, the state's line,
     and what can be done about it. A device's clock far ahead (decision
     97) and an offline device's late changes (decision 92) are said here,
     and change nothing. Read again every few seconds while shown. -->
<script lang="ts">
  import type { SyncStatus } from "../core/api";
  import { useApp } from "../nav/context";
  import { aheadWords, isTrouble } from "./words";

  const POLL_MS = 2_000;
  const { library } = useApp();
  /** Told when the folder may have changed, and when its first round is done. */
  const { onfolder }: { onfolder: () => void } = $props();
  let status = $state.raw<SyncStatus | null>(null);
  let failed = $state(false);
  /** What a press couldn't do, said until the next press (reads don't clear it). */
  let undone = $state<string | null>(null);
  let busy = $state(false);
  const CHOICE_NOT_KEPT = "Kata couldn't keep that choice, so sync is as it was. Try again.";
  const NOT_DONE = "Kata couldn't do that just now. Try again.";
  const NOT_USED = "Kata couldn't use that folder. Check its drive or cloud folder is there, then try again.";
  let reads = 0;

  async function read() {
    const asked = ++reads;
    try {
      const found = await library.core.syncStatus();
      if (asked === reads) {
        const firstRound = status !== null && status.lastOkMs === null && found.lastOkMs !== null;
        status = found;
        failed = false;
        if (firstRound) onfolder();
      }
    } catch {
      if (asked === reads) failed = true;
    }
  }

  $effect(() => {
    void read();
    const timer = setInterval(() => void read(), POLL_MS);
    return () => clearInterval(timer);
  });

  /** As `act`, for what may change the folder. */
  async function choose(action: () => Promise<unknown>, problem: string) {
    await act(action, problem);
    onfolder();
  }

  async function act(action: () => Promise<unknown>, problem: string) {
    if (busy) return;
    busy = true;
    undone = null;
    try {
      await action();
    } catch {
      undone = problem;
    } finally {
      busy = false;
      await read();
    }
  }

  const trouble = $derived(status !== null && isTrouble(status.state.kind));
</script>

<section class="sync" aria-labelledby="sync-heading" data-sync data-state={status?.state.kind}>
  <h2 id="sync-heading" class="section">Sync</h2>
  {#if status}
    <div class="card">
      {#if status.folder !== null}
        <p class="folder"><span class="key">Folder</span> <span data-sync-folder>{status.folder}</span></p>
      {/if}
      <p class="line" class:trouble role="status" data-sync-line data-trouble={trouble ? "" : undefined}>
        {#if trouble}<span class="mark" aria-hidden="true">!</span>{/if}{status.line}
      </p>
      {#if status.clockAhead}
        <p class="said" data-clock-ahead>
          Kata on {status.clockAhead.device} has its clock about {aheadWords(status.clockAhead.aheadMs)} ahead. Set its clock right; Rewind can undo what it did meanwhile.
        </p>
      {/if}
      {#if status.offlineNote}
        <p class="said" data-offline-note>Changes made on another device before your last rewind have just synced, on top of it. Rewind again if you need to.</p>
      {/if}
      <div class="actions">
        {#if status.folder === null}
          <button class="pill go" disabled={busy} onclick={() => choose(() => library.core.syncChoose(), CHOICE_NOT_KEPT)}>Choose a folder</button>
        {:else}
          {#if status.state.kind === "folderGone"}
            <button class="pill go" disabled={busy} onclick={() => choose(() => library.core.syncUseFolder(), NOT_USED)}>Use this folder</button>
          {:else}
            <button class="pill" disabled={busy} onclick={() => act(() => library.core.syncNow(), NOT_DONE)}>Sync now</button>
          {/if}
          <button class="pill" disabled={busy} onclick={() => choose(() => library.core.syncChoose(), CHOICE_NOT_KEPT)}>Change folder</button>
          <button class="pill" disabled={busy} onclick={() => choose(() => library.core.syncDeviceOnly(), CHOICE_NOT_KEPT)}>Keep on this device only</button>
        {/if}
      </div>
    </div>
    {#if status.folder === null}
      <p class="note">Sync through a folder your devices share, such as iCloud Drive. Kata makes its own folder there, called Kata, or uses the one already there.</p>
    {/if}
  {/if}
  {#if undone}<p class="note problem" role="alert" data-sync-not-kept>{undone}</p>{/if}
  {#if failed}<p class="note problem" role="alert">Kata couldn't read how sync stands. It tries again shortly.</p>{/if}
</section>

<style>
  .card {
    display: grid;
    gap: 0.5rem;
    padding: 0.875rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  p {
    margin: 0;
  }

  .folder {
    font-size: 0.875rem;
    overflow-wrap: anywhere;
  }

  .key {
    color: var(--muted);
    font-weight: 600;
  }

  .line {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    font-weight: 500;
  }

  .line.trouble {
    color: var(--danger);
  }

  .mark {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 1.25rem;
    height: 1.25rem;
    border-radius: 50%;
    background: var(--danger);
    color: var(--surface);
    font-size: 0.8125rem;
    font-weight: 700;
    transform: translateY(0.1875rem);
  }

  .said {
    padding-inline-start: 0.75rem;
    box-shadow: inset 2px 0 0 var(--line);
    font-size: 0.875rem;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-top: 0.25rem;
  }

  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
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
