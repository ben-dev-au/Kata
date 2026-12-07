<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Says the library's latest read failed, so what is shown may be out of date, with a way to read again. -->
<script lang="ts">
  import type { Library } from "./library.svelte";

  const { library }: { library: Library } = $props();
</script>

<div class="unread" data-library-unread>
  <p role="alert">Kata couldn't read your library.</p>
  <button class="again" onclick={() => void library.settle()}>Try again</button>
</div>

<style>
  .unread {
    position: absolute;
    inset-inline: 1rem;
    bottom: calc(env(safe-area-inset-bottom) + 1rem);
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
