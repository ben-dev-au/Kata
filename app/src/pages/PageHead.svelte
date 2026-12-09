<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A page's heading: its title, a line under it, and back when it was opened over another. -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";
  import { useApp } from "../nav/context";

  interface Props {
    title: string;
    sub?: string;
    /** Show back: the page was opened over another. */
    back?: boolean;
    /** What back does, when not closing the page (Settings going back to where it was chosen from). */
    onback?: () => void;
  }

  const { title, sub, back = false, onback }: Props = $props();
  const { router } = useApp();
</script>

{#if back}
  <div class="nav">
    <button class="back" onclick={() => (onback ? onback() : router.back())}><Icon name="back" />Back</button>
  </div>
{/if}
<header>
  <h1 class="title" tabindex="-1">{title}</h1>
  {#if sub}<p class="sub">{sub}</p>{/if}
</header>

<style>
  .nav {
    display: flex;
    align-items: center;
    min-height: 2.75rem;
    margin: 0 -0.25rem 0.375rem;
  }

  .back {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    min-height: 2.75rem;
    padding: 0 0.5rem 0 0.125rem;
    border: 0;
    border-radius: 1.375rem;
    background: none;
    color: var(--muted);
    font-size: 0.9375rem;
    cursor: pointer;
  }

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

  .sub {
    margin: 0.125rem 0 0;
    color: var(--muted);
    font-size: 0.90625rem;
  }
</style>
