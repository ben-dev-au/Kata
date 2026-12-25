<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The phone's tabs: the four places, at the bottom, clear of the home bar. -->
<script lang="ts">
  import { useApp } from "./context";
  import Icon, { type IconName } from "./Icon.svelte";
  import type { Place } from "./router.svelte";

  const TABS: readonly [Place, string, IconName][] = [
    ["home", "Home", "home"],
    ["browse", "Browse", "search"],
    ["stats", "Stats", "stats"],
    ["settings", "Settings", "settings"],
  ];

  const { router } = useApp();
</script>

<nav class="tabs" data-tabs aria-label="Places">
  {#each TABS as [place, label, icon] (place)}
    <button
      class:on={router.place === place}
      data-place={place}
      aria-current={router.place === place ? "page" : undefined}
      onclick={() => router.go(place)}><Icon name={icon} />{label}</button
    >
  {/each}
</nav>

<style>
  .tabs {
    --icon-ground: var(--surface);
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    padding: 0.375rem 0.5rem max(0.5rem, env(safe-area-inset-bottom));
    background: var(--surface);
    box-shadow: 0 -1px 0 var(--rule);
  }

  button {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 0.1875rem;
    min-height: 3.25rem;
    padding: 0.25rem 0;
    border: 0;
    border-radius: 0.75rem;
    background: none;
    color: var(--muted);
    font-size: 0.71875rem;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .on {
    color: var(--ink);
    font-weight: 600;
  }
</style>
