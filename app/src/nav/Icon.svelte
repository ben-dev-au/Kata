<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts" module>
  interface Shape {
    readonly paths: readonly string[];
    /** Circles as [x, y, radius]; `filled` ones take the colour they sit on: `--icon-ground`, else the sidebar's. */
    readonly circles?: readonly (readonly [number, number, number])[];
    readonly filled?: boolean;
  }

  // The prototype's icons, on a 20 by 20 grid.
  const ICONS = {
    home: { paths: ["M3.5 9 10 3.8 16.5 9v7a1 1 0 0 1-1 1H12v-4.5H8V17H4.5a1 1 0 0 1-1-1z"] },
    search: { paths: ["m13 13 3.8 3.8"], circles: [[9, 9, 5.3]] },
    stats: { paths: ["M4.5 16.5v-5M8.5 16.5v-10M12.5 16.5v-7M16.5 16.5V9"] },
    user: { paths: ["M4 17c.8-3.2 3.2-4.8 6-4.8s5.2 1.6 6 4.8"], circles: [[10, 7, 3.2]] },
    settings: { paths: ["M3.5 6.5h13M3.5 13.5h13"], circles: [[7.5, 6.5, 2], [12.5, 13.5, 2]], filled: true },
    back: { paths: ["M12 4.5 6.5 10l5.5 5.5"] },
    chevron: { paths: ["M8 5l5 5-5 5"] },
    plus: { paths: ["M10 4.5v11M4.5 10h11"] },
    close: { paths: ["M5.5 5.5l9 9M14.5 5.5l-9 9"] },
    more: { paths: [], circles: [[5, 10, 1.3], [10, 10, 1.3], [15, 10, 1.3]] },
    clock: { paths: ["M10 6.2V10l2.6 1.6"], circles: [[10, 10, 6.4]] },
    // A deck with decks inside it.
    stack: { paths: ["M4 7.5h12v8H4z", "M5.5 5.2h9", "M7 3h6"] },
    // A deck: a card on another, as an empty square would pass for a sign the font lacks.
    deck: { paths: ["M3.5 7.5h11v8h-11z", "M5.5 5H17v8"] },
    // Comes round again: the next review.
    again: { paths: ["M15.6 8.4A6 6 0 1 0 16 11", "M16.2 4.6v3.9h-3.9"] },
    tick: { paths: ["M5 10.5l3.2 3.2L15 6.5"] },
    archive: { paths: ["M3.5 5h13v3.2h-13z", "M4.6 8.2V15a1 1 0 0 0 1 1h8.8a1 1 0 0 0 1-1V8.2", "M8.2 11h3.6"] },
    bin: { paths: ["M4 6h12", "M8 6V4.4h4V6", "M5.6 6l.7 9.6a1 1 0 0 0 1 .9h5.4a1 1 0 0 0 1-.9l.7-9.6"] },
    up: { paths: ["M10 16V4.5M5.5 9 10 4.5 14.5 9"] },
    down: { paths: ["M10 4v11.5M5.5 11 10 15.5l4.5-4.5"] },
    // What a sort key's values are: counts, a share, dates, or text.
    count: { paths: ["M7.6 3.8 6 16.2M14 3.8l-1.6 12.4M3.8 7.6h12.6M3.6 12.4h12.6"] },
    share: { paths: ["M15.5 4.5l-11 11"], circles: [[6, 6, 2], [14, 14, 2]] },
    // Something coming in: an arrow down into a tray.
    import: { paths: ["M10 3.5v8.5M6.5 8.5 10 12l3.5-3.5", "M4 12.5v3.5h12v-3.5"] },
    plug: { paths: ["M7.5 3.5v3.5M12.5 3.5v3.5", "M5.5 7h9v2.5a4.5 4.5 0 0 1-9 0z", "M10 14v2.5"] },
    date: { paths: ["M4 5.6h12v10.6H4z", "M4 9h12", "M7.4 3.6v3.4M12.6 3.6v3.4"] },
    text: { paths: ["M3 15.5 6.6 4.5l3.6 11M4.2 12h4.8", "M12.4 9.5h4.2l-4.2 6h4.2"] },
    filter: { paths: ["M4 5h12l-4.7 5.6V16l-2.6-1.5v-3.9z"] },
    columns: { paths: ["M3.5 5h13v10.5h-13z", "M8 5v10.5M12.2 5v10.5"] },
    look: { paths: ["M10 3.6v12.8", "M12.6 5.6v8.8M15 7.6v4.8"], circles: [[10, 10, 6.4]] },
    info: { paths: ["M10 9v4.5M10 6.4v.1"], circles: [[10, 10, 6.4]] },
    // Working on a picture: what a drag draws, taking it back, looking closer.
    box: { paths: ["M3.5 5.5h13v9h-13z"] },
    oval: { paths: ["M3 10a7 5 0 1 0 14 0a7 5 0 1 0-14 0z"] },
    undo: { paths: ["M7 4 3.5 7.5 7 11", "M3.5 7.5H12a4.3 4.3 0 0 1 0 8.6H8.5"] },
    zoom: { paths: ["m13 13 3.8 3.8", "M9 6.8v4.4M6.8 9h4.4"], circles: [[9, 9, 5.3]] },
    picture: { paths: ["M3 4.5h14v11H3z", "m3.6 14 4.2-4.4 3 3 2.2-2 3.6 3.4"] },
    // Where the cards live: a cloud, a folder, this device alone.
    cloud: { paths: ["M6.2 15.5h8.1a3.2 3.2 0 0 0 .3-6.4 4.7 4.7 0 0 0-9.1 1.3 2.6 2.6 0 0 0 .7 5.1z"] },
    folder: { paths: ["M3.5 6V15a1 1 0 0 0 1 1h11a1 1 0 0 0 1-1V7.6a1 1 0 0 0-1-1H10L8.3 4.5H4.5a1 1 0 0 0-1 1z"] },
    device: { paths: ["M3.5 5h13v8.5h-13z", "M7.5 16.5h5M10 13.5v3"] },
  } satisfies Record<string, Shape>;

  export type IconName = keyof typeof ICONS;
</script>

<script lang="ts">
  const { name }: { name: IconName } = $props();
  const shape: Shape = $derived(ICONS[name]);
</script>

<svg class="icon" viewBox="0 0 20 20" aria-hidden="true">
  {#each shape.paths as d (d)}
    <path {d} />
  {/each}
  {#each shape.circles ?? [] as [cx, cy, r] (`${cx},${cy}`)}
    <circle {cx} {cy} {r} class:filled={shape.filled} />
  {/each}
</svg>

<style>
  .icon {
    width: 1.25rem;
    height: 1.25rem;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.7;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .filled {
    fill: var(--icon-ground, var(--sidebar));
  }
</style>
