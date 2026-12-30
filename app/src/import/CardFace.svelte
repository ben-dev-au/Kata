<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One card of the file as it will be studied, once imported as things
     are chosen: one that stays as it is here, as it is. -->
<script lang="ts">
  import type { CardAs } from "../core/api";
  import Preview from "../editor/Preview.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import { Latest } from "./latest";
  import { sideOf } from "./settle";
  import Unread from "./Unread.svelte";
  import { plural } from "./words";

  const { flow, path, card }: { flow: ImportFlow; path: readonly string[]; card: string } = $props();
  let look = $state.raw<CardAs | null>(null);
  let read = $state(false);
  /** How many times in a row it couldn't be read. */
  let failures = $state(0);
  /** Counts each time it's asked to read it again. */
  let tries = $state(0);
  const latest = new Latest();
  /** The side it still has nothing for. */
  const lacks = $derived(look?.lacks == null ? null : sideOf(look.lacks));

  $effect(() => {
    void flow.plan?.version;
    void tries;
    latest.run(
      flow.look(path, card),
      (found) => {
        look = found;
        read = true;
        failures = 0;
      },
      () => {
        look = null;
        failures += 1;
      },
    );
    return () => latest.cancel();
  });
</script>

{#if look}
  <div class="face" class:waits={look.images > 0} data-card-face>
    {#if lacks === "front"}<p class="lacks">Nothing on the front yet</p>{/if}
    {#key look}
      <Preview card={{ kind: look.kind, front: look.front, back: look.back, extra: look.extra, choices: look.choices }} answered fixed failedSays="Kata can't show this card before it's imported." />
    {/key}
    {#if lacks === "back"}<p class="lacks">Nothing on the back yet</p>{/if}
  </div>
  {#if look.images > 0}
    <p data-look-images>{look.images === 1 ? "Its picture shows" : `${plural(look.images, "picture")} show`} once it's imported.</p>
  {/if}
{:else if failures > 0}
  <div data-card-unread><Unread words="This card couldn't be read." {failures} onagain={() => (tries += 1)} /></div>
{:else if read}
  <p>This card can't come in as things are chosen.</p>
{/if}

<style>
  .face {
    display: grid;
    gap: 0.875rem;
    padding: 1rem 1.125rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
    overflow-wrap: anywhere;
  }

  /* Not to be had until it's imported: the line below says so. */
  .face :global(img:not([src])),
  .waits :global(.missing) {
    display: none;
  }

  p {
    margin: 0.625rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
    line-height: 1.45;
  }

  .lacks {
    margin: 0;
    color: var(--ink);
    font-size: inherit;
    font-weight: 700;
  }

  .lacks:last-child {
    padding-top: 0.875rem;
    box-shadow: inset 0 1.5px 0 var(--danger);
  }
</style>
