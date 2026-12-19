<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The daily backups, each restorable into a library of its own, kept on
     this device only; and the libraries this device keeps, to open one in
     place of the other. Opening one reloads the page, so every screen reads
     the library now open. -->
<script lang="ts">
  import { answersWaiting, CoreError, type BackupInfo, type LibraryInfo, type RestoredLibrary } from "../core/api";
  import { useApp } from "../nav/context";
  import { dateWords } from "../nav/days";
  import { sizeWords } from "./words";

  const { library } = useApp();
  /** Changes when the backups may be another folder's. */
  const { folders }: { folders: number } = $props();
  let backups = $state.raw<BackupInfo[] | null>(null);
  let libraries = $state.raw<LibraryInfo[]>([]);
  // What restoring gave, shown in the row of the backup restored.
  let restored = $state.raw<{ from: string; library: RestoredLibrary } | null>(null);
  // The backup a restore failed for, and whether it didn't read whole
  // (it may still be downloading).
  let failed = $state<{ id: string; unread: boolean } | null>(null);
  let busy = $state(false);
  let problem = $state<string | null>(null);
  // Each list's own failure, cleared when that list next reads.
  let backupsUnread = $state(false);
  let librariesUnread = $state(false);

  $effect(() => {
    void [library.changes, folders];
    void listBackups();
    void listLibraries();
  });

  /** Lists of backups asked for: an older one never shows over a newer. */
  let asked = 0;
  /** The value of `folders` the backups shown were listed at. */
  let listedAt = 0;

  async function listBackups() {
    const ask = ++asked;
    const at = folders;
    const found = await library.core.backups().catch(() => null);
    if (ask !== asked) return;
    backupsUnread = found === null;
    // What is shown stays through a failed read, unless it may be another folder's.
    if (found !== null || at !== listedAt) {
      backups = found;
      listedAt = at;
    }
  }

  async function listLibraries() {
    try {
      libraries = await library.core.libraries();
      librariesUnread = false;
    } catch {
      librariesUnread = true;
    }
  }

  async function restore(backup: BackupInfo) {
    if (busy) return;
    busy = true;
    restored = null;
    failed = null;
    problem = null;
    try {
      restored = { from: backup.id, library: await library.core.restoreBackup(backup.id) };
      await listLibraries();
    } catch (error) {
      const why = error instanceof CoreError ? error.detail.kind : null;
      if (why === "badId") {
        // Listed from a folder no longer in use, or gone since.
        backups = null;
        await listBackups();
        problem = `The backups have changed, so nothing was restored.${(backups ?? []).length > 0 ? " Here they are now: choose again." : ""}`;
      } else {
        failed = { id: backup.id, unread: why === "unreadable" };
      }
    } finally {
      busy = false;
    }
  }

  async function open(other: LibraryInfo) {
    if (busy) return;
    busy = true;
    problem = null;
    try {
      await library.core.openLibrary(other.id);
      location.reload();
    } catch (error) {
      problem = answersWaiting(error)
        ? "Some answers are still being saved to this library. Try again once they are."
        : `${notYet(error) ?? `Kata couldn't open ${other.label}`}. The library open now stays open.`;
      busy = false;
    }
  }

  /** Why opening was refused for now (another opening, an import or a
   *  `kata` command at work), as the core says it, or `null`. */
  function notYet(error: unknown): string | null {
    if (!(error instanceof CoreError) || error.detail.kind !== "notYet") return null;
    const why = error.detail.message;
    return why.charAt(0).toUpperCase() + why.slice(1);
  }

  function imagesWords(missing: number): string {
    if (missing === 0) return "";
    return ` ${missing === 1 ? "1 image" : `${String(missing)} images`} its cards show aren't on this device.`;
  }
</script>

<section aria-labelledby="backups-heading">
  <h2 id="backups-heading" class="section">Backups</h2>
  {#if backups && backups.length === 0}
    <p class="row" data-backups-none>No backups yet. Kata makes one each day.</p>
  {:else if backups}
    <ul class="rows">
      {#each backups as backup (backup.id)}
        <li class="row" data-backup>
          <p>
            <span class="day">{dateWords(backup.day)}</span>
            <span class="size">{sizeWords(backup.size)}</span>
            {#if backup.partial}<span class="partial">Partial: made by a device missing some changes.</span>{/if}
          </p>
          <button class="pill" disabled={busy} onclick={() => restore(backup)}>Restore to a new library</button>
          {#if restored?.from === backup.id}
            <p class="result" role="status" data-restore-result>
              Restored as {restored.library.label}: a library of its own on this device, with sync off. Your library is as it was.{imagesWords(
                restored.library.missingImages,
              )}
            </p>
          {:else if failed?.id === backup.id}
            <p class="result problem" role="alert">
              Kata couldn't restore this backup. {failed.unread ? "It may still be downloading; try again soon." : "Try again."}
            </p>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="note">Restoring makes a new library on this device, with sync off. The library open now is left as it is.</p>
    <p class="note">Backups stay in the folder they were made in, so changing the sync folder starts a new list.</p>
  {/if}
  {#if backupsUnread}<p class="note problem" role="alert">Kata couldn't list the backups.</p>{/if}
  {#if librariesUnread}<p class="note problem" role="alert">Kata couldn't list the libraries on this device.</p>{/if}
  {#if problem}<p class="note problem" role="alert">{problem}</p>{/if}
</section>

<!-- Shown whenever there is another library to open, including the main
     one when the list couldn't name the library open. -->
{#if libraries.some((each) => !each.open)}
  <section aria-labelledby="libraries-heading">
    <h2 id="libraries-heading" class="section">Libraries on this device</h2>
    <ul class="rows">
      {#each libraries as each (each.id)}
        <li class="row" data-library data-open={each.open ? "" : undefined}>
          <p>{each.label}</p>
          {#if each.open}
            <span class="open"><span class="mark" aria-hidden="true"></span>Open now</span>
          {:else}
            <button class="pill" disabled={busy} onclick={() => open(each)}>Open</button>
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  p {
    margin: 0;
  }

  .rows {
    display: grid;
    gap: 0.5rem;
    margin: 0;
    padding: 0;
    list-style: none;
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
    display: flex;
    flex: 1 1 14rem;
    flex-wrap: wrap;
    gap: 0.125rem 0.75rem;
    align-items: baseline;
  }

  .day {
    font-weight: 600;
  }

  .size {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }

  .partial {
    flex-basis: 100%;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .row .result {
    display: block;
    flex-basis: 100%;
    font-size: 0.8125rem;
  }

  .open {
    display: inline-flex;
    gap: 0.375rem;
    align-items: center;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .mark {
    width: 0.5rem;
    height: 0.5rem;
    border-radius: 50%;
    background: var(--ink);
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
