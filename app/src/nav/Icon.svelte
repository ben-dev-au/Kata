<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts" module>
  interface Shape {
    readonly paths: readonly string[];
    /** Circles as [x, y, radius]; `filled` ones take the sidebar's colour. */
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
    fill: var(--sidebar);
  }
</style>
