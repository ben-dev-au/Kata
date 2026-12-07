<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Review's place: a full page that grows out of its button and shrinks back. Study fills it later. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { growFrom, shrinkInto } from "../motion/grow";
  import { useApp } from "../nav/context";

  const { review, motion, library } = useApp();
  const scope = review.scope;
  const what = $derived(scope.kind === "all" ? "Every deck" : (library.deck(scope.deck)?.name ?? ""));
  let layer: HTMLElement;
  let content: HTMLElement;
  let done: HTMLButtonElement;
  let closing = false;

  onMount(() => {
    const from = review.from;
    if (from && !motion.reduced) {
      growFrom(layer, content, from.getBoundingClientRect());
    }
    done.focus();
  });

  async function close() {
    if (closing) {
      return;
    }
    closing = true;
    // Closed while still growing: shrink from where it is now, not from full size.
    for (const animation of layer.getAnimations({ subtree: true })) {
      animation.finish();
    }
    const from = review.from;
    if (!motion.reduced) {
      await shrinkInto(layer, content, from?.isConnected ? from.getBoundingClientRect() : null);
    }
    review.closed();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      void close();
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="review" data-review role="dialog" aria-modal="true" aria-labelledby="review-title" bind:this={layer}>
  <div class="content" bind:this={content}>
    <h1 id="review-title">{review.title}</h1>
    <p class="what" dir="auto">{what}</p>
    <p>Your cards show here, one at a time.</p>
    <button class="done" data-review-close bind:this={done} onclick={close}>Done</button>
  </div>
</div>

<style>
  .review {
    position: fixed;
    inset: 0;
    z-index: 20;
    background: var(--surface);
    transform-origin: 0 0;
  }

  .content {
    display: grid;
    align-content: start;
    gap: 1rem;
    max-width: 40rem;
    margin: 0 auto;
    padding: calc(env(safe-area-inset-top) + 1.25rem) 1.125rem calc(env(safe-area-inset-bottom) + 1.5rem);
  }

  h1 {
    margin: 0;
    font-size: 1.75rem;
    font-weight: 700;
    letter-spacing: -0.015em;
  }

  p {
    margin: 0;
    color: var(--muted);
  }

  .what {
    color: var(--ink);
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .done {
    justify-self: start;
    min-height: 3rem;
    padding: 0 1.25rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font-weight: 600;
    cursor: pointer;
  }
</style>
