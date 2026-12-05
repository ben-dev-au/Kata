<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The app's frame: tabs on the phone or a sidebar on the desktop, around the page stack. -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { MediaQuery } from "svelte/reactivity";
  import { provideApp } from "./context";
  import type { Library } from "./library.svelte";
  import { OPENED_PAGES, PLACE_PAGES, isOpened } from "./pages";
  import { PLACES, Router } from "./router.svelte";
  import Sidebar from "./Sidebar.svelte";
  import { onBackSwipe } from "./swipe";
  import Tabs from "./Tabs.svelte";

  const { library }: { library: Library } = $props();

  const router = new Router();
  // The library is set once by the app, for the shell's life.
  // svelte-ignore state_referenced_locally
  provideApp({ router, library });

  /** From this width, a sidebar instead of tabs. */
  const wide = new MediaQuery("min-width: 760px");
  let pages: HTMLElement;

  onMount(() => onBackSwipe(pages, () => router.back()));

  // A page opened moves focus to its title, so a screen reader reads it.
  $effect(() => {
    const key = router.current.key;
    if (router.lastMove === "push") {
      void tick().then(() => pages.querySelector<HTMLElement>(`[data-key="${key}"] h1`)?.focus());
    }
  });

  function typing(target: EventTarget | null): boolean {
    return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
  }

  function onkeydown(event: KeyboardEvent) {
    const command = event.metaKey || event.ctrlKey;
    const place = command && !event.altKey && !event.shiftKey ? PLACES[Number(event.key) - 1] : undefined;
    if (place) {
      event.preventDefault();
      router.go(place);
    } else if ((event.key === "Escape" && !command && !typing(event.target)) || (command && event.key === "[")) {
      if (router.back()) {
        event.preventDefault();
      }
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="app" class:wide={wide.current} data-shell>
  {#if wide.current}<Sidebar />{/if}
  <div class="pages" data-pages bind:this={pages}>
    {#each router.entries as entry (entry.key)}
      {@const top = entry === router.current}
      {@const page = entry.page}
      <section class="page" data-page={page} data-key={entry.key} data-top={top ? "" : undefined} inert={!top}>
        {#if isOpened(page)}
          {@const Opened = OPENED_PAGES[page]}
          <Opened params={entry.params} />
        {:else}
          {@const Place = PLACE_PAGES[page]}
          <Place />
        {/if}
      </section>
    {/each}
  </div>
  {#if !wide.current}<Tabs />{/if}
</div>

<style>
  .app {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    height: 100dvh;
  }

  .app.wide {
    grid-template-rows: none;
    grid-template-columns: 15.625rem minmax(0, 1fr);
  }

  .pages {
    position: relative;
    min-height: 0;
    overflow: hidden;
  }

  .page {
    position: absolute;
    inset: 0;
    overflow-x: hidden;
    overflow-y: auto;
    padding: calc(env(safe-area-inset-top) + 1.25rem) 1.125rem 1.5rem;
    background: var(--bg);
    touch-action: pan-y;
  }

  /* Pages under the top one keep their place and scroll, out of sight. */
  .page[inert] {
    visibility: hidden;
  }

  .wide .page {
    padding: 2.125rem 2.75rem 2.75rem;
  }
</style>
