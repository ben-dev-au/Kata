<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The day's ring (decisions 129 and 131): done today green, new blue, due
     red, clockwise from the top, with a number in the middle; a closed
     green ring and the pen tick once done; a faint track and 0 at rest. -->
<script lang="ts">
  import { ringArcs, ringParts } from "./ring";

  interface Props {
    done: number;
    fresh: number;
    due: number;
    /** The number in the middle: cards, or minutes. */
    left: number;
    /** Under the ring: "due", "to do", "min" or "done"; none on the Ready panel's key side. */
    under?: string | null;
    /** The Ready panel's large ring. */
    large?: boolean;
  }

  const { done, fresh, due, left, under = null, large = false }: Props = $props();
  const R = 15.5;
  const C = 2 * Math.PI * R;
  const finished = $derived(fresh + due === 0 && done > 0);
  const arcs = $derived(ringArcs(ringParts(done, fresh, due), C, 2.2));
  const n = (count: number) => count.toLocaleString("en-AU");
</script>

<span class="ring" class:large data-ring data-finished={finished || undefined} aria-hidden="true">
  <span class="r">
    <svg class="arcs" viewBox="0 0 36 36">
      {#if arcs.length === 0}
        <circle class="track" cx="18" cy="18" r={R} />
      {/if}
      {#each arcs as arc (arc.kind)}
        <circle class={arc.kind} data-arc={arc.kind} cx="18" cy="18" r={R} stroke-dasharray="{arc.length.toFixed(2)} {C.toFixed(2)}" stroke-dashoffset={(-arc.start).toFixed(2)} />
      {/each}
    </svg>
    {#if finished}
      <svg class="tick" data-tick viewBox="0 0 24 20">
        <path d="M2.4 11 Q5.8 13.2 9.1 18.4 Q13.9 7.2 22.6 1.2" class="stroke" />
        <path d="M2.4 11 Q5.8 13.2 9.1 18.4 Q13.9 7.2 22.6 1.2" transform="translate(.5 .4)" class="echo" />
      </svg>
    {:else}
      <span class="mid">
        <b class:faint={left === 0} data-left>{n(left)}</b>
        {#if large && under !== null}<small>{under}</small>{/if}
      </span>
    {/if}
  </span>
  {#if !large && under !== null}<small>{under}</small>{/if}
</span>

<style>
  .ring {
    display: grid;
    justify-items: center;
    gap: 0.125rem;
    width: 2.75rem;
  }

  .r {
    position: relative;
    display: grid;
    place-items: center;
    width: 2.375rem;
    height: 2.375rem;
  }

  .arcs {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    transform: rotate(-90deg);
  }

  circle {
    fill: none;
    stroke-width: 3.4;
  }

  .track {
    stroke-width: 3.2;
    stroke: var(--rule);
  }

  .done {
    stroke: var(--done);
  }

  .fresh {
    stroke: var(--fresh);
  }

  .due {
    stroke: var(--due-soft);
  }

  .mid {
    position: relative;
    display: grid;
    justify-items: center;
    gap: 0.25rem;
  }

  b {
    position: relative;
    font-size: 0.9375rem;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }

  b.faint {
    color: var(--new-faint);
  }

  .tick {
    position: relative;
    width: 1.125rem;
    height: 0.9375rem;
    fill: none;
    stroke: var(--pen);
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .stroke {
    stroke-width: 2.2;
    opacity: 0.85;
  }

  .echo {
    stroke-width: 1.1;
    opacity: 0.3;
  }

  small {
    color: var(--muted);
    font-size: 0.6875rem;
    line-height: 1;
  }

  .large {
    width: auto;
  }

  .large .r {
    width: 5.5rem;
    height: 5.5rem;
  }

  :global(.wide) .large .r {
    width: 6rem;
    height: 6rem;
  }

  .large b {
    font-size: 1.75rem;
    line-height: 1;
    letter-spacing: -0.01em;
  }

  .large .tick {
    width: 2rem;
    height: 1.75rem;
  }
</style>
