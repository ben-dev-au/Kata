<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A short notice floating above the page's foot, with its one button: what the library notices share. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  interface Props extends HTMLAttributes<HTMLDivElement> {
    wide: boolean;
    children: Snippet;
    /** The button, styled as the notice's own. */
    action: Snippet;
  }

  const { wide, children, action, ...rest }: Props = $props();
</script>

<div class="floating" class:wide {...rest}>
  <div class="words">{@render children()}</div>
  <div class="action">{@render action()}</div>
</div>

<style>
  .floating {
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

  .words {
    min-width: 0;
  }

  .words :global(p) {
    margin: 0;
  }

  .action {
    flex: none;
  }

  .action :global(button) {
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
