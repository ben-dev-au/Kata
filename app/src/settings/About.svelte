<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings › About: the version, the licence, and the web demo's own notes. -->
<script lang="ts">
  import { useApp } from "../nav/context";
  import PageHead from "../pages/PageHead.svelte";
  import StartAgain from "../pages/StartAgain.svelte";
  import Panel from "./Panel.svelte";

  const { library } = useApp();
  /** The web demo: whether what is done here is kept in this browser; unknown until it says. */
  let kept = $state<boolean | null>(null);
  $effect(() => {
    library.core.keepsProgress?.().then(
      (answer) => (kept = answer),
      () => (kept = null),
    );
  });
</script>

<PageHead title="About" back />
<Panel title="Kata">
  <div class="words">
    <p data-version>Kata {__KATA_VERSION__}</p>
    <p class="note">Free software under the GNU Affero General Public License, version 3 or later. Your library is kept on your devices, and exports to an open format any program can read.</p>
  </div>
</Panel>
{#if library.core.startAgain}
  <Panel title="This demo">
    <div class="words">
      {#if kept === false}
        <p class="note" data-keeps-progress="no">This browser won't let the demo keep anything, so what you do here goes when you close the tab.</p>
      {:else if kept}
        <p class="note" data-keeps-progress="yes">This demo keeps what you do in this browser only. Safari may clear it after 7 days without a visit.</p>
      {/if}
      <StartAgain startAgain={() => library.core.startAgain?.() ?? Promise.resolve()} />
    </div>
  </Panel>
{/if}

<style>
  .words {
    display: grid;
    justify-items: start;
    gap: 0.5rem;
    padding: var(--space-pad);
  }

  p {
    margin: 0;
  }

  .note {
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
