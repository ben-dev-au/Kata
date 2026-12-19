<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Why Home is empty, as `line` for the ready bar to say: how many changes
     have come in to a device joining a folder, what sync waits for or is
     stopped by, that the folder holds no cards yet (or couldn't all be
     read), or that every deck is archived. Sync is asked every second while shown; the library is read
     after the first good round and each that brings changes in, and once a
     deck arrives Home shows it instead. -->
<script lang="ts">
  import type { SyncStatus } from "../core/api";
  import { useApp } from "../nav/context";
  import { isTrouble, noCardsLine } from "../sync/words";

  const POLL_MS = 1_000;
  const { library } = useApp();
  let { line = $bindable(null) }: { line?: string | null } = $props();

  let status = $state.raw<SyncStatus | null>(null);
  let reads = 0;
  /** The good round the library was last read for: until the first, an empty library isn't known to be empty. */
  let readAfter = $state<number | null>(null);
  /** The newest round that brought changes in which the library hasn't been read for, whatever rounds follow it. */
  let incoming = $state<number | null>(null);
  let reading = false;

  async function read() {
    const asked = ++reads;
    const found = await library.core.syncStatus().catch(() => null);
    if (asked !== reads || found === null) return;
    status = found;
    if (found.lastOkMs === null) return;
    if (found.changed > 0 && found.lastOkMs !== readAfter) incoming = found.lastOkMs;
    if (reading) return;
    if (readAfter === null || incoming !== null || library.unread) {
      await readLibrary(found.lastOkMs);
    }
  }

  /** Read the library after the round at `round`; a read that fails is tried again at the next look. */
  async function readLibrary(round: number) {
    const covers = incoming;
    reading = true;
    await library.settle();
    reading = false;
    if (library.unread) return;
    readAfter = round;
    if (incoming === covers) incoming = null;
  }

  $effect(() => {
    void read();
    const timer = setInterval(() => void read(), POLL_MS);
    return () => clearInterval(timer);
  });

  $effect(() => {
    line = said();
  });

  function said(): string | null {
    const archived = library.hiddenDecks.length > 0 ? "All your decks are archived." : null;
    if (status === null) return archived;
    const { state, folder } = status;
    switch (state.kind) {
      case "syncing":
        return state.claimed > 0
          ? `Bringing in your cards… ${state.applied.toLocaleString("en-AU")} of ${state.claimed.toLocaleString("en-AU")} changes`
          : "Bringing in your cards…";
      case "starting":
      case "waitingForIcloud":
      case "waiting":
        return status.line;
      case "folderGone":
        // The status's own line names a button that is on that page.
        return "The sync folder is missing, or looks new. See Sync and backups.";
      default:
    }
    if (isTrouble(state.kind)) return status.line;
    if (archived !== null || folder === null) return archived;
    // Cards that came in but aren't read yet are never said to be missing.
    if (incoming !== null) return "Bringing in your cards…";
    if (readAfter === null || library.unread) return "Looking for your cards…";
    return noCardsLine(folder, status.skipped > 0);
  }
</script>
