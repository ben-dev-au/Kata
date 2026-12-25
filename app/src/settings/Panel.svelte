<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings that belong together, in one panel under their heading. -->
<script lang="ts">
  import type { Snippet } from "svelte";

  const { title, children }: { title: string; children: Snippet } = $props();
  const id = $props.id();
</script>

<section class="group" aria-labelledby={id}>
  <h2 class="section" {id}>{title}</h2>
  <div class="panel">{@render children()}</div>
</section>

<style>
  .group {
    max-width: 40rem;
  }

  .group + :global(.group) {
    margin-top: var(--space-part);
  }

  .panel {
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }
</style>
