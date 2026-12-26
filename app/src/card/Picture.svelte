<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A card's picture with its boxes over it. While a question is asked its
     part has a gold edge and a question mark; what is covered is grey; the
     answer is highlighted, as a cloze's is. Only being read, the boxes are
     outlined and numbered, with their names in a list. -->
<script lang="ts">
  import type { Ask } from "./ask";
  import { appIfAny } from "../nav/context";
  import { namesIn, type ShownBox, type ShownPicture } from "./shown-picture";
  import { onPart, WHOLE, type View } from "./zoom";
  import { zoomGestures } from "./zoom-gestures";

  interface Props {
    picture: ShownPicture;
    ask: Ask | null;
    /** No buttons: the picture is inside one. */
    plain?: boolean;
  }

  const { picture, ask, plain = false }: Props = $props();
  const app = appIfAny();

  /** `mark` is the highlighter's ink under a shown part's edge. */
  type Look = "asked" | "shown" | "mark" | "covered" | "read" | "label";

  let view = $state.raw<View>(WHOLE);
  /** The view last changed by a button: it glides there. */
  let glides = $state(false);
  let others = $state(false);
  /** Width over height, once the picture is read. */
  let shape = $state<number | null>(null);
  let widest = $state(0);
  let missing = $state(false);

  function lookOf(box: ShownBox): Look | null {
    if (box.form === "text") return "label";
    if (ask === null) return "read";
    if (box.numbers.includes(ask.cloze)) return ask.shown ? "shown" : "asked";
    return box.covers && !(ask.shown && others) ? "covered" : null;
  }

  const drawn = $derived(
    picture.boxes.flatMap((box): { box: ShownBox; look: Look }[] => {
      const look = lookOf(box);
      if (look === null) return [];
      return look === "shown" ? [{ box, look: "mark" }, { box, look }] : [{ box, look }];
    }),
  );
  const numbers = $derived([...new Set(picture.boxes.flatMap((b) => b.numbers))].sort((a, b) => a - b));
  const covering = $derived(ask !== null && picture.boxes.some((b) => b.form !== "text" && b.covers && !b.numbers.includes(ask.cloze)));

  function says(look: Look): string | undefined {
    return look === "asked" ? "The part being asked, covered" : look === "shown" ? "The part that was asked" : undefined;
  }

  function measure(event: Event) {
    const image = event.currentTarget as HTMLImageElement;
    const { naturalWidth: width, naturalHeight: height } = image;
    missing = false;
    shape = width > 0 && height > 0 ? width / height : null;
    // A small photograph blurs when enlarged far; a drawing never does.
    widest = /\.svg$/.test(picture.src ?? "") ? Infinity : width * 2;
  }

  function zoom() {
    glides = !(app?.motion.reduced ?? false);
    if (view.z > 1) {
      view = WHOLE;
      return;
    }
    const part = picture.boxes.find((b) => ask !== null && b.numbers.includes(ask.cloze));
    view = part ? onPart((part.left + part.width / 2) / 100, (part.top + part.height / 2) / 100) : onPart(0.5, 0.5);
  }

  function leaveFocus(row: HTMLElement) {
    const press = (event: MouseEvent) => event.preventDefault();
    row.addEventListener("mousedown", press);
    return () => row.removeEventListener("mousedown", press);
  }

  const gestures = zoomGestures({
    view: () => view,
    look: (next) => {
      glides = false;
      view = next;
    },
    one: () => true,
  });
</script>

{#snippet picked()}
  <div
    class="sheet"
    class:glides
    data-picture-sheet
    style:transform="translate({view.x * 100}%, {view.y * 100}%) scale({view.z})"
    style:--z={view.z}
  >
    <img src={picture.src} alt={picture.alt} draggable="false" onload={measure} onerror={() => (missing = true)} />
    {#if !missing}
      {#each drawn as { box, look }, i (i)}
        <span
          class="box {box.form}"
          data-look={look}
          role={says(look) === undefined ? undefined : "img"}
          aria-label={says(look)}
          aria-hidden={says(look) === undefined && look !== "label" ? "true" : undefined}
          style:left="{box.left}%"
          style:top="{box.top}%"
          style:width={look === "label" ? undefined : `${String(box.width)}%`}
          style:height={look === "label" ? undefined : `${String(box.height)}%`}
          style:font-size={look === "label" ? `${String(box.height)}cqh` : undefined}
          style:transform={box.turn === 0 ? undefined : `rotate(${String(box.turn)}deg)`}
        >
          {#if box.form === "polygon"}
            <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><polygon points={box.points} /></svg>
          {:else if look !== "label"}<i class="fill"></i>{/if}
          {#if look === "label"}{box.name}{:else if look === "asked"}<b>?</b>{:else if look === "read" && box.numbers.length > 0}<b class="tag">{box.numbers.join(", ")}</b>{/if}
        </span>
      {/each}
    {/if}
  </div>
{/snippet}

{#if plain}
  <span class="frame" class:sized={shape !== null} style:--shape={shape} style:--widest="{Math.min(widest, 9999)}px" data-picture>{@render picked()}</span>
{:else}
  <div class="frame" class:sized={shape !== null} style:--shape={shape} style:--widest="{Math.min(widest, 9999)}px" data-picture data-zoomed={view.z > 1 ? "" : undefined} {@attach gestures}>
    {@render picked()}
  </div>
  <!-- Pressed with a pointer, they leave the focus where it was: Space goes on to show the answer. -->
  <div class="under" {@attach leaveFocus}>
    <button type="button" onclick={zoom}>{view.z > 1 ? "Whole picture" : "Zoom in"}</button>
    {#if ask?.shown && covering}
      <button type="button" onclick={() => (others = !others)}>{others ? "Cover the others" : "Show the others"}</button>
    {/if}
  </div>
{/if}
{#if missing}<p class="missing">This picture isn't on this device.</p>{/if}
{#if ask === null && numbers.length > 0}
  <ol class="names" data-picture-names>
    {#each numbers as number (number)}
      <li><span class="number">{number}</span> <span dir="auto">{namesIn(picture.boxes, number).join(", ") || "No name"}</span></li>
    {/each}
  </ol>
{/if}

<style>
  .frame {
    display: block;
    position: relative;
    overflow: hidden;
    max-width: 100%;
    margin: 0.75rem auto 0;
    border-radius: 6px;
    background: var(--picture-paper);
    box-shadow: 0 0 0 1px var(--rule);
    touch-action: pan-y;
    user-select: none;
    -webkit-user-select: none;
  }

  .sized {
    width: min(100%, var(--widest), var(--shape) * var(--picture-tallest, 60dvh));
    aspect-ratio: var(--shape);
    container-type: size;
  }

  .frame[data-zoomed] {
    touch-action: none;
    cursor: grab;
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

  .box {
    position: absolute;
    display: grid;
    place-items: center;
    transform-origin: 0 0;
    color: var(--picture-ink);
    line-height: 1;
  }

  .fill {
    position: absolute;
    inset: 0;
    border: calc(var(--edge, 0px) / var(--z)) solid var(--edge-colour, transparent);
    border-radius: calc(4px / var(--z));
    background: var(--fill);
  }

  .ellipse .fill {
    border-radius: 50%;
  }

  svg {
    position: absolute;
    inset: 0;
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

  [data-look="covered"] {
    --fill: var(--picture-cover);
    --edge: 2px;
    --edge-colour: var(--picture-cover-edge);
  }

  [data-look="asked"] {
    --fill: var(--picture-paper);
    --edge: 3px;
    --edge-colour: var(--picture-edge);
  }

  /* A highlighter: what is under it stays as dark. On a dark picture, where
     that can't show, the edge does. */
  [data-look="mark"] {
    --fill: var(--picture-mark);
    mix-blend-mode: multiply;
  }

  [data-look="shown"] {
    --fill: transparent;
    --edge: 2px;
    --edge-colour: var(--picture-edge);
  }

  [data-look="read"] {
    --fill: transparent;
    --edge: 2px;
    --edge-colour: var(--picture-cover-edge);
  }

  .box b {
    position: relative;
    font-size: calc(1.0625rem / var(--z));
    font-weight: 600;
  }

  .box .tag {
    position: absolute;
    left: 0;
    bottom: 100%;
    min-width: 1.125rem;
    padding: 0.125rem 0.25rem;
    border-radius: 4px 4px 0 0;
    background: var(--picture-ink);
    color: var(--picture-paper);
    font-size: calc(0.75rem / var(--z));
    text-align: center;
  }

  [data-look="label"] {
    padding: 0 0.15em;
    background: var(--picture-paper);
    white-space: nowrap;
  }

  .under {
    display: flex;
    justify-content: space-between;
    margin: 0.375rem -0.5rem 0;
  }

  .under button {
    min-height: 2.25rem;
    padding: 0 0.5rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 0.9375rem;
    font-weight: 500;
    cursor: pointer;
  }

  .under button:hover {
    background: var(--sunk);
    color: var(--ink);
  }

  .missing {
    margin: 0.5rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .names {
    display: grid;
    gap: 0.375rem;
    margin: 0.5rem 0 0;
    padding: 0;
    list-style: none;
    font-size: 0.9375rem;
  }

  .names li {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
  }

  .number {
    min-width: 1.5rem;
    padding: 0.125rem 0.25rem;
    border-radius: 4px;
    background: var(--picture-cover);
    color: var(--picture-ink);
    font-weight: 600;
    font-size: 0.8125rem;
    text-align: center;
  }
</style>
