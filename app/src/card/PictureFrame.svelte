<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A picture in the frame it is shown in: as large as it can be without
     blurring or outgrowing the page, enlarged by `view`, with what is laid
     over it sized as parts of the picture. A sliver of a picture gets a
     larger frame as it is enlarged. Says so when it isn't here. -->
<script lang="ts" module>
  /** The least width and height, in pixels, an enlarged picture is read through. */
  const READABLE = 160;
</script>

<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import type { HTMLAttributes } from "svelte/elements";
  import { frameAt, NO_ROOM, type Room, type View } from "./zoom";

  interface Props extends HTMLAttributes<HTMLElement> {
    src: string | null;
    alt: string;
    view: View;
    /** The view was last changed by a button: it glides there. */
    glides?: boolean;
    /** Inside a button, where only spans may go. */
    plain?: boolean;
    /** The picture is drawn on: a finger never scrolls the page from it. */
    draws?: boolean;
    /** Width over height, once the picture is read. */
    onshape?: (shape: number) => void;
    /** How far the frame may grow as the picture is enlarged, once that is known or changes. */
    onroom?: (room: Room) => void;
    /** What goes over the picture, once there is one. */
    children: Snippet;
    /** What goes under the picture, once there is one. */
    under?: Snippet;
  }

  const { src, alt, view, glides = false, plain = false, draws = false, onshape, onroom, children, under, ...rest }: Props = $props();
  let shape = $state<number | null>(null);
  let widest = $state(0);
  let failed = $state(false);
  /** The picture's whole size on the page. */
  let across = $state(0);
  let down = $state(0);
  const room = $derived.by((): Room => {
    if (shape === null || across === 0 || down === 0) return NO_ROOM;
    return { x: Math.max(1, READABLE / across), y: Math.max(1, READABLE / down) };
  });
  const frame = $derived(frameAt(view.z, room));
  const missing = $derived(failed || src === null);

  $effect(() => {
    const now = room;
    // Told once for each change of it, whatever is read in answer.
    untrack(() => onroom?.(now));
  });

  function measure(event: Event) {
    const image = event.currentTarget as HTMLImageElement;
    const { naturalWidth: width, naturalHeight: height } = image;
    failed = false;
    shape = width > 0 && height > 0 ? width / height : null;
    // A small photograph blurs when enlarged far; a drawing never does.
    widest = /\.svg$/.test(src ?? "") ? Infinity : width * 2;
    if (shape !== null) {
      onshape?.(shape);
    }
  }
</script>

<svelte:element
  this={plain ? "span" : "div"}
  {...rest}
  class="frame"
  class:sized={shape !== null}
  class:draws
  hidden={missing}
  style:--shape={shape}
  style:--framed={shape === null ? undefined : (shape * frame.x) / frame.y}
  style:--grown={frame.x}
  style:--widest="{Math.min(widest, 9999)}px"
  data-picture
  data-zoomed={view.z > 1 ? "" : undefined}
>
  <span
    class="sheet"
    class:glides
    data-picture-sheet
    bind:offsetWidth={across}
    bind:offsetHeight={down}
    style:transform="translate({view.x * 100}%, {view.y * 100}%) scale({view.z})"
    style:--z={view.z}
  >
    <img {src} {alt} draggable="false" onload={measure} onerror={() => (failed = true)} />
    {#if !missing}{@render children()}{/if}
  </span>
</svelte:element>
{#if missing}<p class="missing">This picture isn't on this device.</p>{:else}{@render under?.()}{/if}

<style>
  .frame {
    display: block;
    position: relative;
    overflow: hidden;
    /* Not even the browser scrolls it, to a box in use: the view goes there. */
    overflow: clip;
    max-width: 100%;
    margin: var(--picture-gap, 0.75rem) auto 0;
    border-radius: 6px;
    background: var(--picture-paper);
    box-shadow: 0 0 0 1px var(--rule);
    touch-action: pan-y;
    user-select: none;
    -webkit-user-select: none;
  }

  .frame[hidden] {
    display: none;
  }

  .sized {
    width: min(100%, var(--widest) * var(--grown), var(--shape) * var(--picture-tallest, 60dvh) * var(--grown));
    aspect-ratio: var(--framed);
  }

  .sized .sheet {
    width: calc(100% / var(--grown));
    aspect-ratio: var(--shape);
    container-type: size;
  }

  .frame[data-zoomed] {
    touch-action: none;
    cursor: grab;
  }

  .frame.draws {
    touch-action: none;
    cursor: crosshair;
  }

  .sheet {
    display: block;
    position: relative;
    transform-origin: 0 0;
  }

  .glides {
    transition: transform 180ms ease-out;
  }

  img {
    display: block;
    width: 100%;
    max-width: none;
    height: auto;
  }

  .missing {
    margin: 0.5rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
