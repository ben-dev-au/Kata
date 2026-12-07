<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Says the library's latest read failed, so what is shown may be out of date, with a way to read again. -->
<script lang="ts">
  import type { Library } from "./library.svelte";

  const { library, wide }: { library: Library; wide: boolean } = $props();
  /** Tries that failed, so each failure is said again as a new alert. */
  let tries = $state(0);

  async function again() {
    await library.settle();
    if (library.unread) {
      tries += 1;
    } else if (document.activeElement === null || document.activeElement === document.body) {
      // This line, and the button focus was on, are gone: on to the page.
      document.querySelector<HTMLElement>("[data-top] h1")?.focus({ preventScroll: true });
    }
  }
</script>

<div class="unread" class:wide data-library-unread>
  {#key tries}<p role="alert">Kata couldn't read your library.</p>{/key}
  <button class="again" onclick={() => void again()}>Try again</button>
</div>

<style>
  .unread {
    position: absolute;
    inset-inline: 1rem;
    /* On the phone the tabs below already keep clear of the screen's edge. */
    bottom: 1rem;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    max-width: 30rem;
    margin-inline: auto;
    padding: 0.5rem 0.5rem 0.5rem 1rem;
    border-radius: 1rem;
    background: var(--surface);
    box-shadow: var(--shadow-raised);
    font-size: 0.9375rem;
  }

  .wide {
    bottom: calc(env(safe-area-inset-bottom) + 1rem);
  }

  p {
    margin: 0;
  }

  .again {
    flex: none;
    min-height: 2.75rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
</style>
