<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A card's state as a small mark: an open ring (new), half filled
     (learning), solid red (due: red asks for attention), a tick (mastered). -->
<script lang="ts">
  import type { CardState } from "../core/api";

  const { state }: { state: CardState } = $props();
</script>

<svg class="mark {state}" viewBox="0 0 12 12" aria-hidden="true">
  {#if state === "new"}
    <circle cx="6" cy="6" r="4.4" class="ring" />
  {:else if state === "learning"}
    <circle cx="6" cy="6" r="4.4" class="ring" />
    <path d="M6 1.6a4.4 4.4 0 0 1 0 8.8z" class="fill" />
  {:else if state === "due"}
    <circle cx="6" cy="6" r="5.2" class="fill" />
  {:else}
    <circle cx="6" cy="6" r="5.4" class="fill" />
    <path d="M3.5 6.1l1.7 1.7 3.3-3.5" class="check" />
  {/if}
</svg>

<style>
  .mark {
    flex: none;
    width: 0.75rem;
    height: 0.75rem;
  }

  .ring {
    fill: none;
    stroke: currentColor;
    stroke-width: 1.6;
  }

  .fill {
    fill: currentColor;
  }

  .check {
    fill: none;
    stroke: var(--surface);
    stroke-width: 1.6;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .new {
    color: var(--muted);
  }

  .learning {
    color: var(--learn);
  }

  .due {
    color: var(--danger);
  }

  .mastered {
    color: var(--done);
  }
</style>
