<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A short notice floating above the page's foot, with its one button: what the library notices share. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";

  interface Props extends HTMLAttributes<HTMLDivElement> {
    children: Snippet;
    /** The button, styled as the notice's own. */
    action: Snippet;
  }

  const { children, action, ...rest }: Props = $props();
</script>

<div class="floating" data-floating {...rest}>
  <div class="words">{@render children()}</div>
  <div class="action">{@render action()}</div>
</div>

<style>
  /* Placed by the shell's column of notices, above the page's foot. */
  .floating {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    width: 100%;
    max-width: 30rem;
    margin-inline: auto;
    padding: 0.5rem 0.5rem 0.5rem 1rem;
    border-radius: 1rem;
    background: var(--surface);
    box-shadow: var(--shadow-raised);
    font-size: 0.9375rem;
    pointer-events: auto;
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
