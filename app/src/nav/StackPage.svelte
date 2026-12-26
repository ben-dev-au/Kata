<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One page of the stack. With room for both, each of Settings' pages
     stands beside its list, which has the way back, so topics are a press apart. -->
<script lang="ts">
  import SettingsList from "../settings/SettingsList.svelte";
  import BackTo from "./BackTo.svelte";
  import { providePage, useApp } from "./context";
  import { nameOf } from "./page-names";
  import { OPENED_PAGES, PLAIN_PAGES, isOpened } from "./pages";
  import type { Entry } from "./router.svelte";
  import { FIRST_PAGE, isSettingsPage } from "./settings-pages";

  const { entry, besideList }: { entry: Entry; besideList: boolean } = $props();
  const { router, library } = useApp();
  /** The topic beside the list, or null when there is no list. */
  const topic = $derived(!besideList || router.place !== "settings" ? null : entry.page === "settings" ? FIRST_PAGE : isSettingsPage(entry.page) ? entry.page : null);
  const page = $derived(topic ?? entry.page);
  providePage({
    get entry() {
      return entry;
    },
    get framed() {
      return topic !== null;
    },
    get top() {
      return router.current.key === entry.key;
    },
    leave: () => (topic === null ? router.back() : router.returnToPrevious()),
  });
</script>

{#if topic !== null}
  {#if router.previous}<BackTo name={nameOf(router.previous, library)} onback={() => void router.returnToPrevious()} />{/if}
  <p class="name">Settings</p>
{/if}
<div class:framed={topic !== null}>
  {#if topic !== null}<div class="list"><SettingsList current={topic} /></div>{/if}
  <div class="shown" data-shown-page={page}>
    {#if isOpened(page)}
      {@const Opened = OPENED_PAGES[page]}
      <Opened params={entry.params} entryKey={entry.key} />
    {:else}
      {@const Plain = PLAIN_PAGES[page]}
      <Plain />
    {/if}
  </div>
</div>

<style>
  .name {
    margin: 0 0 1.25rem;
    font-size: 2.125rem;
    font-weight: 700;
    letter-spacing: -0.015em;
    line-height: 1.15;
  }

  .framed {
    display: grid;
    grid-template-columns: 13.5rem minmax(0, 1fr);
    align-items: start;
    gap: 2.25rem;
  }

  .list {
    position: sticky;
    top: 0;
  }

  .shown {
    min-width: 0;
  }
</style>
