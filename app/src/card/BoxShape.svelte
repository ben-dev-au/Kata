<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A box's own shape, filling it. Its colours come from what holds it:
     `--fill`, `--edge` (a width that stays the same zoomed) and
     `--edge-colour`. -->
<script lang="ts">
  import type { BoxForm } from "./picture";

  interface Props {
    form: BoxForm;
    /** A polygon's corners, as an SVG's `points` in a box 100 by 100. */
    points: string;
  }

  const { form, points }: Props = $props();
</script>

{#if form === "polygon"}
  <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><polygon {points} /></svg>
{:else}
  <i class:round={form === "ellipse"}></i>
{/if}

<style>
  i,
  svg {
    position: absolute;
    inset: 0;
  }

  i {
    border: calc(var(--edge, 0px) / var(--z)) solid var(--edge-colour, transparent);
    border-radius: calc(4px / var(--z));
    background: var(--fill);
  }

  .round {
    border-radius: 50%;
  }

  svg {
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  polygon {
    fill: var(--fill);
    stroke: var(--edge-colour, transparent);
    stroke-width: var(--edge, 0);
    vector-effect: non-scaling-stroke;
  }
</style>
