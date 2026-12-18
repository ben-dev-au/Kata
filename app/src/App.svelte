<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { CoreError, type CoreApi, type OpenFailure } from "./core/api";
  import { chooseCore } from "./core/choose";
  import { Library } from "./nav/library.svelte";
  import Shell from "./nav/Shell.svelte";
  import QuitDialog from "./nav/QuitDialog.svelte";
  import FirstLaunch from "./pages/FirstLaunch.svelte";
  import OpenError from "./pages/OpenError.svelte";

  interface Props {
    /** The core to use; chosen from where the app runs when not given. */
    core?: CoreApi;
  }

  const { core }: Props = $props();

  let library = $state<Library | null>(null);
  let failed = $state<{ reason: OpenFailure; folder: string } | null>(null);
  /** Decision 70: where the cards live is asked once, before Home. */
  let asking = $state(false);
  /** The core chosen, once it is: the quit dialog asks it whether a quit is held. */
  let chosenCore = $state.raw<CoreApi | null>(null);

  /** Once the first screen has drawn, mark it and tell the core, for launch timing. */
  async function reportPainted(chosen: CoreApi): Promise<void> {
    await tick();
    // The second frame's callback runs only once the first has been drawn.
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        performance.mark("kata:first-paint");
        chosen.launched().catch(() => undefined);
      });
    });
  }

  onMount(() => {
    let stopWatchingDay: (() => void) | undefined;
    let unmounted = false;
    void (async () => {
      let chosen: CoreApi | null = null;
      try {
        chosen = core ?? (await chooseCore());
        chosenCore = chosen;
        const loading = new Library(chosen);
        await loading.load();
        // Unknown, it isn't asked: Sync and backups can choose a folder later.
        // A build without sync (the web demo) never asks.
        const first = chosen.capabilities.sync ? await chosen.firstLaunch().catch(() => false) : false;
        if (unmounted) {
          return;
        }
        asking = first;
        library = loading;
        stopWatchingDay = loading.watchDay();
      } catch (error) {
        // Every failure reaches a screen: a core whose code didn't load, one
        // that opened but can't be read (a damaged page, say) and one that
        // couldn't be opened.
        failed =
          error instanceof CoreError && error.detail.kind === "openFailed"
            ? { reason: error.detail.reason, folder: error.detail.folder }
            : { reason: "unknown", folder: "" };
      }
      if (chosen) {
        await reportPainted(chosen);
      }
    })();
    return () => {
      unmounted = true;
      stopWatchingDay?.();
    };
  });
</script>

{#if failed}
  <OpenError
    reason={failed.reason}
    folder={failed.folder}
    startAgain={chosenCore?.startAgain ? () => chosenCore?.startAgain?.() ?? Promise.resolve() : undefined}
  />
{:else if library && asking}
  <FirstLaunch core={library.core} onchosen={() => (asking = false)} />
{:else if library}
  <Shell {library} />
{/if}
{#if chosenCore}
  <QuitDialog core={chosenCore} />
{/if}
