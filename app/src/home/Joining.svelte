<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Why Home is empty, as `line` for the ready bar to say: how many changes
     have come in to a device joining a folder, what sync waits for or is
     stopped by, that the folder holds no cards yet (or couldn't all be
     read), or that every deck is archived. Sync is asked every second while
     shown; the library is read after the first good round and each that
     brings changes in, and once a deck arrives Home shows it instead. -->
<script lang="ts">
  import type { SyncStatus } from "../core/api";
  import { useApp } from "../nav/context";
  import { isTrouble, noCardsLine } from "../sync/words";

  const POLL_MS = 1_000;
  const { library } = useApp();
  let { line = $bindable(null) }: { line?: string | null } = $props();

  let status = $state.raw<SyncStatus | null>(null);
  let reads = 0;
  /** What the library was last read for: when a round had last brought changes in by then. Until the first good round, an empty library isn't known to be empty. */
  let readFor = $state.raw<{ brought: number | null } | null>(null);
  /** A round has brought changes in which the library hasn't been read for yet, whatever rounds follow it. */
  const incoming = $derived(status !== null && status.broughtMs !== null && status.broughtMs !== readFor?.brought);
  let reading = false;

  async function read() {
    const asked = ++reads;
    const found = await library.core.syncStatus().catch(() => null);
    if (asked !== reads || found === null) return;
    status = found;
    if (found.lastOkMs === null || reading) return;
    if (readFor === null || incoming || library.unread) await readLibrary(found.broughtMs);
  }

  /** Read the library, with changes last brought in at `brought`; a read that fails is tried again at the next look. */
  async function readLibrary(brought: number | null) {
    reading = true;
    await library.settle();
    reading = false;
    if (!library.unread) readFor = { brought };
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
    if (incoming) return "Bringing in your cards…";
    if (readFor === null || library.unread) return "Looking for your cards…";
    return noCardsLine(folder, status.unread);
  }
</script>
