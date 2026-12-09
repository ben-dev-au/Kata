<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Says the library's latest read failed, so what is shown may be out of date, with a way to read again. -->
<script lang="ts">
  import Floating from "./Floating.svelte";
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

<Floating {wide} data-library-unread>
  {#key tries}<p role="alert">Kata couldn't read your library.</p>{/key}
  {#snippet action()}<button onclick={() => void again()}>Try again</button>{/snippet}
</Floating>
