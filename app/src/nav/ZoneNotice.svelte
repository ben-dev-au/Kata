<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Says the core doesn't know the device's time zone, so days run in UTC meanwhile: never silently a few hours out. -->
<script lang="ts">
  import { readSetting, writeSetting } from "../settings/stored";
  import { unknownZoneWords } from "./day";
  import Floating from "./Floating.svelte";
  import type { Library } from "./library.svelte";

  const { library }: { library: Library } = $props();
  /** Where the zone put away is kept, so its notice stays away at the next launch. */
  const KEY = "kata.zone-notice-put-away";
  /** The zone whose notice was put away: a different one is said again. */
  let putAway = $state<string | null>(readSetting(KEY));

  function putItAway(zone: string) {
    putAway = zone;
    writeSetting(KEY, zone);
  }

  // Once a read finds the zone changed (to one the core knows, or another it
  // doesn't), the one put away is forgotten: coming back to it says it again.
  $effect(() => {
    if (putAway !== null && library.dayRead !== null && library.unknownZone !== putAway) {
      putAway = null;
      writeSetting(KEY, null);
    }
  });
</script>

<!-- Always there, so what is added to it is read out. -->
<div role="status">
  {#if library.unknownZone !== null && library.unknownZone !== putAway && !library.unread}
    {@const zone = library.unknownZone}
    <Floating data-zone-notice>
      <p>{unknownZoneWords(zone)}</p>
      {#snippet action()}<button onclick={() => putItAway(zone)}>OK</button>{/snippet}
    </Floating>
  {/if}
</div>
