<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Said in place of what couldn't be read, with a way to read it again. -->
<script lang="ts">
  import { onDestroy } from "svelte";

  interface Props {
    words: string;
    /** How many times in a row it couldn't be: each is said. */
    failures: number;
    onagain: () => void;
  }

  const { words, failures, onagain }: Props = $props();
  /** The heading over it, once pressed: there when this is gone. */
  let heading: HTMLElement | null = null;

  onDestroy(() => {
    const to = heading;
    // Read now, and the button that asked gone with this.
    if (to !== null) queueMicrotask(() => document.activeElement === document.body && to.focus({ preventScroll: true }));
  });

  function again({ currentTarget }: MouseEvent & { currentTarget: HTMLElement }) {
    heading = currentTarget.closest("[data-section], [data-card-look]")?.querySelector<HTMLElement>("h3, [data-look-title]") ?? null;
    onagain();
  }
</script>

<p>{#key failures}<span role="alert">{words}</span>{/key} <button type="button" onclick={again} data-read-again>Try again</button></p>

<style>
  p {
    margin: 0;
    line-height: 1.45;
  }

  button {
    min-height: 2.75rem;
    padding: 0 0.25rem;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }
</style>
