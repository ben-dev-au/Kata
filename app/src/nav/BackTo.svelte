<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The way back, named for the page it goes to. -->
<script lang="ts">
  import Icon from "./Icon.svelte";

  const { name, onback }: { name: string | null; onback: () => void } = $props();
</script>

<div class="nav">
  <button class="back" aria-label={name === null ? "Back" : `Back to ${name}`} onclick={onback}><Icon name="back" /><span dir="auto">{name ?? "Back"}</span></button>
</div>

<style>
  .nav {
    display: flex;
    align-items: center;
    min-height: 2.75rem;
    margin: 0 -0.25rem 0.375rem;
  }

  .back {
    max-width: min(100%, 20rem);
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

  /* A deck's name can be very long: the start of it is enough here. */
  span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
