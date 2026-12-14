<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A device joining a folder, its Home still empty: how many changes have
     come in, or what sync waits for, as `line` for the ready bar to say.
     Read every second while shown; a round that brings changes in reads
     the library again, and once a deck arrives Home shows it instead. -->
<script lang="ts">
  import type { SyncStatus } from "../core/api";
  import { useApp } from "../nav/context";

  const POLL_MS = 1_000;
  const { library } = useApp();
  let { line = $bindable(null) }: { line?: string | null } = $props();

  let status = $state.raw<SyncStatus | null>(null);
  let reads = 0;
  /** The last good round seen, so each one bringing changes reads the library once. */
  let lastRound: number | null = null;

  async function read() {
    const asked = ++reads;
    const found = await library.core.syncStatus().catch(() => null);
    if (asked !== reads || found === null) return;
    status = found;
    if (found.lastOkMs !== null && found.lastOkMs !== lastRound) {
      lastRound = found.lastOkMs;
      if (found.changed > 0) await library.settle();
    }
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
    const state = status?.state;
    switch (state?.kind) {
      case "syncing":
        return state.claimed > 0
          ? `Bringing in your cards… ${state.applied.toLocaleString("en-AU")} of ${state.claimed.toLocaleString("en-AU")} changes`
          : "Bringing in your cards…";
      case "starting":
      case "waitingForIcloud":
      case "waiting":
        return status?.line ?? null;
      default:
        return null;
    }
  }
</script>
