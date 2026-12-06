<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { CoreError, type CoreApi, type OpenFailure } from "./core/api";
  import { chooseCore } from "./core/choose";
  import { Library } from "./nav/library.svelte";
  import Shell from "./nav/Shell.svelte";
  import OpenError from "./pages/OpenError.svelte";

  interface Props {
    /** The core to use; chosen from where the app runs when not given. */
    core?: CoreApi;
  }

  const { core }: Props = $props();

  let library = $state<Library | null>(null);
  let failed = $state<{ reason: OpenFailure; folder: string } | null>(null);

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
    void (async () => {
      const chosen = core ?? (await chooseCore());
      const loading = new Library(chosen);
      try {
        await loading.load();
        library = loading;
      } catch (error) {
        if (error instanceof CoreError && error.detail.kind === "openFailed") {
          failed = { reason: error.detail.reason, folder: error.detail.folder };
        } else {
          throw error;
        }
      }
      await reportPainted(chosen);
    })();
  });
</script>

{#if failed}
  <OpenError reason={failed.reason} folder={failed.folder} />
{:else if library}
  <Shell {library} />
{/if}
