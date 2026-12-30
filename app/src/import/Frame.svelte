<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A table of the import page: the names stay put while the other columns
     go by, and which sides have more shows by an arrow, a fade and a deeper
     edge. Its rows are drawn by the screen; how they line up is here. -->
<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Icon from "../nav/Icon.svelte";

  /** A grid's columns, and the least width they fit in. `--name`, `--pin` and `--last` stand for the names' column, its narrowest, and a last one that fills what shows. */
  interface Tracks {
    readonly columns: string;
    readonly least: string;
  }

  interface Props {
    label: string;
    wide: Tracks;
    phone: Tracks;
    /** The headings take two lines. */
    tall?: boolean;
    head: Snippet;
    children: Snippet;
  }

  const { label, wide, phone, tall = false, head, children }: Props = $props();
  let scroller: HTMLElement;
  let back = $state<HTMLElement>();
  let on = $state<HTMLElement>();
  let before = $state(false);
  let after = $state(false);

  function cue() {
    const held = document.activeElement;
    const isHeld = held !== null && (held === back || held === on);
    before = scroller.scrollLeft > 2;
    after = scroller.scrollLeft < scroller.scrollWidth - scroller.clientWidth - 2;
    // At either end the button pressed goes: the other takes the focus.
    if (isHeld) void tick().then(() => held.isConnected || (back ?? on)?.focus());
  }

  /** The next column over, or the one before. */
  function slide(way: 1 | -1) {
    const [name, ...rest] = [...scroller.querySelectorAll<HTMLElement>("[role=columnheader]")];
    // The names stay put, unless the text is too large for the rest beside them.
    const pinned = name !== undefined && getComputedStyle(name).position === "sticky" ? name.offsetWidth : 0;
    const stops = [0, ...rest.map((one) => one.offsetLeft - pinned)];
    const at = scroller.scrollLeft;
    const to = way > 0 ? stops.find((s) => s > at + 4) : stops.reverse().find((s) => s < at - 4);
    if (to !== undefined) scroller.scrollTo({ left: to, behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
  }

  $effect(() => {
    void wide.least;
    cue();
    const sized = new ResizeObserver(cue);
    sized.observe(scroller);
    return () => sized.disconnect();
  });
</script>

<div class="frame" class:before class:after class:tall data-import-table>
  <div class="scroll" role="table" aria-label={label} bind:this={scroller} onscroll={cue} style:--wide-columns={wide.columns} style:--wide-least={wide.least} style:--phone-columns={phone.columns} style:--phone-least={phone.least}>
    <div class="row head" role="row">{@render head()}</div>
    {@render children()}
  </div>
  {#if before}<button type="button" class="side back" bind:this={back} aria-label="Show the columns before" onclick={() => slide(-1)}><Icon name="back" /></button>{/if}
  {#if after}<button type="button" class="side on" bind:this={on} aria-label="Show more columns" onclick={() => slide(1)}><Icon name="chevron" /></button>{/if}
  <i class="fade" aria-hidden="true"></i>
</div>

<style>
  .frame {
    --head: 2.75rem;
    position: relative;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    container-type: inline-size;
    overflow: hidden;
  }

  .tall {
    --head: 3.25rem;
  }

  .scroll,
  .side {
    --pin: 15rem;
  }

  .scroll {
    --name: minmax(var(--pin), 1fr);
    --columns: var(--wide-columns);
    --least: var(--wide-least);
    position: relative;
    overflow-x: auto;
    overscroll-behavior-x: contain;
    scroll-padding-inline-start: var(--pin);
    scrollbar-width: thin;
  }

  .scroll :global(.row) {
    display: grid;
    grid-template-columns: var(--columns);
    min-width: var(--least);
    min-height: 2.5rem;
  }

  .scroll :global(:is(.row.top, .row.all)) {
    min-height: 3rem;
  }

  .scroll :global(.row.top) {
    border-top: 1px solid var(--rule);
  }

  .scroll :global(.cell) {
    display: flex;
    align-items: center;
    min-width: 0;
  }

  .scroll .head {
    min-height: var(--head);
    font-size: 1rem;
    font-weight: 700;
  }

  .head > :global(.cell:not(.name, .number)) {
    padding-inline-start: 0.625rem;
  }

  /* The names stay put while the other columns go by. */
  .scroll :global(.name) {
    position: sticky;
    left: 0;
    z-index: 1;
    gap: 0.625rem;
    /* Set in only so far, so a deck many levels in still has room for its name. */
    padding-inline: calc(1rem + min(var(--depth, 0), 4) * 1.375rem) 0.5rem;
    background: var(--surface);
  }

  .scroll :global(:is(.all, .now, .all .name, .now .name)) {
    background: var(--soft);
  }

  .scroll :global(.name)::after {
    content: "";
    position: absolute;
    inset: 0 -0.75rem 0 auto;
    width: 0.75rem;
    background: linear-gradient(to right, color-mix(in srgb, var(--ink) 12%, transparent), transparent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.15s;
  }

  .before .scroll :global(.name)::after {
    opacity: 1;
  }

  .scroll :global(.number) {
    justify-content: end;
    padding-inline-end: 0.5rem;
    font-variant-numeric: tabular-nums;
  }

  .scroll :global(.row:not(.head) > .number) {
    color: var(--muted);
  }

  .side {
    position: absolute;
    top: 0;
    z-index: 3;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 2.25rem;
    height: var(--head);
    padding: 0;
    border: 0;
    background: none;
    cursor: pointer;
  }

  .side.on {
    right: 0;
    background: linear-gradient(to right, transparent, var(--surface) 40%);
  }

  .side.back {
    left: calc(var(--pin) - 2.25rem);
    background: linear-gradient(to right, transparent, var(--surface) 40%);
  }

  .side :global(.icon) {
    width: 1.125rem;
    height: 1.125rem;
    stroke-width: 2.2;
  }

  .fade {
    position: absolute;
    inset: 0 0 0 auto;
    z-index: 2;
    width: 3rem;
    background: linear-gradient(to right, transparent, var(--surface) 92%);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.15s;
  }

  .after .fade {
    opacity: 1;
  }

  @media (prefers-reduced-motion: reduce) {
    .fade,
    .scroll :global(.name)::after {
      transition: none;
    }
  }

  /* Half the frame at most: on a narrow phone the columns need the rest. */
  :global(.app:not(.wide)) :is(.scroll, .side) {
    --pin: min(11.75rem, 52cqi);
  }

  :global(.app:not(.wide)) .scroll {
    --name: var(--pin);
    --columns: var(--phone-columns);
    --least: var(--phone-least);
    /* The last column fills what shows beside the names, so scrolling ends on it. */
    --last: clamp(7rem, 100cqi - var(--pin), 11rem);
    scroll-snap-type: x mandatory;
  }

  :global(.app:not(.wide)) .head > :global(.cell:not(.name)) {
    scroll-snap-align: start;
  }

  :global(.app:not(.wide)) .side {
    width: 2.75rem;
  }

  :global(.app:not(.wide)) .side.back {
    left: calc(var(--pin) - 2.75rem);
  }

  :global(.app:not(.wide)) .scroll :global(.row) {
    min-height: 2.75rem;
  }

  :global(.app:not(.wide)) .scroll :global(.name) {
    gap: 0.5rem;
    padding-inline: calc(0.75rem + min(var(--depth, 0), 3) * min(0.75rem, 2.5cqi)) 0.25rem;
    box-shadow: 1px 0 0 var(--rule);
  }

  /* Text so large there's no room beside the names: they take the width, and go by with the rest. */
  @container (max-width: 14rem) {
    :global(.app:not(.wide)) :is(.scroll, .side) {
      --pin: 100cqi;
    }

    :global(.app:not(.wide)) .scroll {
      --last: 100cqi;
      scroll-padding-inline-start: 0;
    }

    :global(.app:not(.wide)) .scroll :global(.name) {
      position: static;
      box-shadow: none;
    }

    /* A column like the others now, to be scrolled back to. */
    :global(.app:not(.wide)) .head > :global(.name) {
      scroll-snap-align: start;
    }

    .scroll :global(.name)::after {
      display: none;
    }

    :global(.app:not(.wide)) .side.back {
      left: 0;
      background: linear-gradient(to left, transparent, var(--surface) 40%);
    }
  }
</style>
