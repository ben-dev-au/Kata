<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Says the core doesn't know the device's time zone, so days run in UTC meanwhile: never silently a few hours out. -->
<script lang="ts">
  import { unknownZoneWords } from "./day";
  import Floating from "./Floating.svelte";
  import type { Library } from "./library.svelte";

  const { library, wide }: { library: Library; wide: boolean } = $props();
  /** The zone whose notice was put away: a different one is said again. */
  let putAway = $state<string | null>(null);
</script>

<!-- Always there, so what is added to it is read out. -->
<div role="status">
  {#if library.unknownZone !== null && library.unknownZone !== putAway}
    {@const zone = library.unknownZone}
    <Floating {wide} data-zone-notice>
      <p>{unknownZoneWords(zone)}</p>
      {#snippet action()}<button onclick={() => (putAway = zone)}>OK</button>{/snippet}
    </Floating>
  {/if}
</div>
