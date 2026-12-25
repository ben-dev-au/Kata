<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A page's heading: its title, a line under it, and back, named for where it
     goes, when it was opened over another. Beside Settings' list the list has
     the way back. -->
<script lang="ts">
  import BackTo from "../nav/BackTo.svelte";
  import { pageIfAny, useApp } from "../nav/context";
  import { nameOf } from "../nav/page-names";

  interface Props {
    title: string;
    sub?: string;
    /** Show back: the page was opened over another. */
    back?: boolean;
  }

  const { title, sub, back = false }: Props = $props();
  const { router, library } = useApp();
  const page = pageIfAny();
  const beneath = $derived(page ? router.beneath(page.entry.key) : null);
</script>

{#if back && !page?.framed}
  <BackTo name={beneath ? nameOf(beneath, library) : null} onback={() => router.back()} />
{/if}
<header class:framed={page?.framed}>
  <h1 class="title" tabindex="-1">{title}</h1>
  {#if sub}<p class="sub">{sub}</p>{/if}
</header>

<style>
  header {
    margin-bottom: 1.25rem;
  }

  .title {
    margin: 0;
    font-size: 1.75rem;
    font-weight: 700;
    letter-spacing: -0.015em;
    line-height: 1.15;
    overflow-wrap: anywhere;
  }

  :global(.wide) .title {
    font-size: 2.125rem;
  }

  /* Settings' own name is the larger one, over the list. */
  :global(.wide) .framed .title {
    font-size: 1.375rem;
  }

  .sub {
    margin: 0.125rem 0 0;
    color: var(--muted);
    font-size: 0.90625rem;
  }
</style>
