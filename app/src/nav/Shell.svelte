<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The app's frame: tabs on the phone or a sidebar on the desktop, around the page stack. -->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { EditorSettings } from "../editor/settings.svelte";
  import { Motion, settleAll } from "../motion/motion.svelte";
  import { driftBeneath, returnFromBeneath, rise, slideIn, slideOut } from "../motion/page";
  import Review from "../review/Review.svelte";
  import { HomeView } from "../home/view.svelte";
  import { StudySettings } from "../review/settings.svelte";
  import { WorkloadSettings } from "../settings/workload.svelte";
  import { BrowseFilter } from "./browse-filter.svelte";
  import { provideApp } from "./context";
  import type { Library } from "./library.svelte";
  import LibraryUnread from "./LibraryUnread.svelte";
  import OpeningNotice from "./OpeningNotice.svelte";
  import ZoneNotice from "./ZoneNotice.svelte";
  import { ReviewLayer } from "./review.svelte";
  import { PLACES, Router } from "./router.svelte";
  import { isSettingsPage } from "./settings-pages";
  import { CardListView } from "../list/view.svelte";
  import Sidebar from "./Sidebar.svelte";
  import StackPage from "./StackPage.svelte";
  import { onBackSwipe } from "./swipe";
  import Tabs from "./Tabs.svelte";
  import { roomForSidebar, roomForSide, roomForTopics } from "./wide";

  const { library }: { library: Library } = $props();

  const router = new Router();
  /** Whether back leaves Settings: from its list, and from any topic with the list beside it. */
  const leavesSettings = () => router.place === "settings" && (router.depth === 0 || (besideList && isSettingsPage(router.current.page)));
  /** Back: close the top page, or go back to where Settings was chosen from. */
  const back = (): boolean => (leavesSettings() ? router.returnToPrevious() : router.back());
  const motion = new Motion();
  const review = new ReviewLayer();
  const browse = new BrowseFilter();
  const study = new StudySettings();
  const editor = new EditorSettings();
  const home = new HomeView();
  // One for the app: pages that show it come and go, and its saves have to stay in one queue.
  // svelte-ignore state_referenced_locally
  const workload = new WorkloadSettings(library.core, () => library.settle());
  const cardLists = new CardListView();
  // The library is set once by the app, for the shell's life.
  // svelte-ignore state_referenced_locally
  provideApp({ router, library, motion, review, browse, study, editor, home, workload, cardLists });

  /** Decks are being chosen on the page shown, and what to do with them stands where the tabs do. */
  const choosing = $derived(home.choosing.has(router.current.key));
  /** The window's width, kept up to date as it is resized. */
  let width = $state(window.innerWidth);
  /** One rem in px, measured, so a change of text size is seen at once. */
  let remPx = $state(parseFloat(getComputedStyle(document.documentElement).fontSize) || 16);
  /**
   * A sidebar instead of tabs from 760 px, but only with room beside it for
   * a page of 20rem at the current text size: on a touch screen the root
   * follows the system text size, which can reach about 53 px.
   */
  const wide = $derived(roomForSidebar(width, remPx));
  /** Settings' list beside the page open, rather than before it. */
  const besideList = $derived(roomForTopics(width, remPx));
  /** A deck's progress and actions beside its decks and cards, rather than among them. */
  const sided = $derived(roomForSide(width, remPx));
  let pages: HTMLElement;
  /** How tall the column of notices is now (0 with none showing), so each page's end can scroll clear of it. */
  let noticesPx = $state(0);

  onMount(() => onBackSwipe(pages, back));
  // Another app asked to show a card, or a search (AnkiConnect's guiBrowse).
  onMount(() =>
    library.core.onBrowseAsked((query, card) => {
      browse.search(query);
      // As one move, which an editor holding the page refuses whole until it is let go.
      // Back from the card comes to Browse, with focus on Browse's own tab.
      if (card === null) router.go("browse");
      else router.open("browse", "card", { id: card }, document.querySelector<HTMLElement>("[data-place=browse]"));
    }),
  );

  const section = (key: number | undefined) => pages.querySelector<HTMLElement>(`[data-key="${String(key)}"]`);

  // Each move, once the pages are drawn: on the phone the page arriving
  // slides over the one beneath, and the one leaving slides off it; on the
  // desktop the page shown rises into place.
  $effect(() => {
    const move = router.lastMove;
    const entries = router.entries;
    untrack(() => {
      const moves = !motion.reduced && move !== "go";
      const top = section(entries.at(-1)?.key);
      if (!moves || !top) {
        return;
      }
      // Stop anything still moving it from the last move.
      for (const animation of top.getAnimations()) {
        animation.cancel();
      }
      if (wide) {
        // Only the topic, where Settings' list stays beside it.
        rise(top.querySelector<HTMLElement>(".framed > [data-shown-page]") ?? top);
      } else if (move === "push") {
        slideIn(top);
        const beneath = section(entries.at(-2)?.key);
        if (beneath) {
          beneath.toggleAttribute("data-beneath", true);
          driftBeneath(beneath, () => beneath.removeAttribute("data-beneath"));
        }
      } else {
        returnFromBeneath(top);
      }
    });
  });

  // Pages closed by back slide off on the phone; elsewhere they go at once.
  $effect(() => {
    const leaving = router.leaving;
    untrack(() => {
      for (const left of leaving) {
        const page = section(left.key);
        // Each slides once, then is forgotten.
        if (page?.hasAttribute("data-sliding")) {
          continue;
        }
        if (page && !motion.reduced && !wide) {
          page.toggleAttribute("data-sliding", true);
          for (const animation of page.getAnimations()) {
            animation.cancel();
          }
          slideOut(page, () => router.forget(left.key));
        } else {
          router.forget(left.key);
        }
      }
    });
  });

  // Motion switched off part-way: everything finishes where it was going.
  $effect(() => {
    if (motion.reduced) {
      settleAll();
    }
  });

  // A page opened moves focus to its title, so a screen reader reads it.
  $effect(() => {
    const key = router.current.key;
    if (router.lastMove === "push") {
      // Without scrolling: the page is still off to the right as it slides in.
      void tick().then(() => pages.querySelector<HTMLElement>(`[data-key="${key}"] h1`)?.focus({ preventScroll: true }));
    }
  });

  function typing(target: EventTarget | null): boolean {
    return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
  }

  function onkeydown(event: KeyboardEvent) {
    if (review.isOpen || document.querySelector("dialog[open]")) {
      // Review and dialogs take their own keys.
      return;
    }
    const command = event.metaKey || event.ctrlKey;
    // By the key's position, not what it types: the 1 key types "&" on
    // AZERTY keyboards.
    const digit = /^(?:Digit|Numpad)([1-9])$/.exec(event.code)?.[1];
    const place = command && !event.altKey && !event.shiftKey && digit ? PLACES[Number(digit) - 1] : undefined;
    if (place) {
      event.preventDefault();
      router.go(place);
    } else if (command && !event.altKey && !event.shiftKey && event.code === "KeyK") {
      // Search, from anywhere.
      event.preventDefault();
      browse.askFocus();
      router.go("browse");
    } else if ((event.key === "Escape" && !command && !typing(event.target) && !choosing && !event.defaultPrevented) || (command && event.key === "[")) {
      if (back()) {
        event.preventDefault();
      }
    }
  }
</script>

<svelte:window {onkeydown} bind:innerWidth={width} />

<span class="rem" aria-hidden="true" bind:clientWidth={remPx}></span>
<div class="app" class:wide={wide} class:sided={sided} data-shell inert={review.isOpen}>
  {#if wide}<Sidebar />{/if}
  <main class="pages" class:noticed={noticesPx > 0} style:--notices="{noticesPx}px" data-pages bind:this={pages}>
    {#each router.rendered as entry (entry.key)}
      {@const top = entry === router.current}
      <section
        class="page"
        data-page={entry.page}
        data-key={entry.key}
        data-top={top ? "" : undefined}
        data-leaving={router.leaving.includes(entry) ? "" : undefined}
        inert={!top}
      >
        <StackPage {entry} {besideList} />
      </section>
    {/each}
    <!-- One column at the page's foot, so a notice never covers another; measured as it changes. -->
    <div class="notices" bind:clientHeight={noticesPx}>
      {#if library.unread}<LibraryUnread {library} />{/if}
      <OpeningNotice {library} />
      <ZoneNotice {library} />
    </div>
  </main>
  {#if !wide && !choosing}<Tabs />{/if}
</div>
{#if review.isOpen}<Review />{/if}

<style>
  .rem {
    position: fixed;
    width: 1rem;
    height: 0;
    visibility: hidden;
    pointer-events: none;
  }

  .app {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    height: 100dvh;
  }

  .app.wide {
    grid-template-rows: none;
    grid-template-columns: 15.625rem minmax(0, 1fr);
  }

  /* Clipped, not hidden: a hidden overflow can still be scrolled by focus,
     which would shift every page sideways mid-slide. */
  .pages {
    position: relative;
    min-height: 0;
    overflow: clip;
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

  /* Pages under the top one keep their place and scroll, out of sight, except
     while one slides over them. */
  .page[inert]:not([data-beneath], [data-leaving]) {
    visibility: hidden;
  }

  .wide .page {
    padding: 2.125rem 2.75rem 2.75rem;
  }

  /* Floating above the page's foot; the column takes no clicks, only the notices in it.
     Each notice keeps its own space above it, so the column is no height at all
     with none showing. */
  .notices {
    position: absolute;
    inset-inline: 1rem;
    /* On the phone the tabs below already keep clear of the screen's edge. */
    bottom: 1rem;
    z-index: 1;
    display: flex;
    flex-direction: column;
    pointer-events: none;
  }

  .notices :global([data-floating]) {
    margin-top: 0.5rem;
  }

  .wide .notices {
    bottom: calc(env(safe-area-inset-bottom) + 1rem);
  }

  /* Room at each page's end for the notices, as tall as they are now, so its
     last rows scroll clear of them. */
  .noticed .page {
    padding-bottom: calc(1.5rem + var(--notices));
  }

  .wide .noticed .page {
    padding-bottom: calc(env(safe-area-inset-bottom) + 1.5rem + var(--notices));
  }
</style>
