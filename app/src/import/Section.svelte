<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One panel of the import page, under its own heading. -->
<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    /** Drawn beside the heading. */
    beside?: Snippet;
    children: Snippet;
    name: string;
  }

  const { title, beside, children, name }: Props = $props();
  const id = $props.id();
</script>

<section aria-labelledby="{id}-title" data-section={name}>
  <header><h3 id="{id}-title" tabindex="-1">{title}</h3>{@render beside?.()}</header>
  {@render children()}
</section>

<style>
  section {
    min-width: 0;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  header {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    min-height: 3rem;
    padding: 0.5rem 1rem;
    border-bottom: 1px solid var(--rule);
  }

  h3 {
    margin: 0;
    font-size: 1.1875rem;
    font-weight: 700;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }

  h3:focus {
    outline: none;
  }

  section :global(.frame) {
    border-radius: 0;
    box-shadow: none;
  }
</style>
