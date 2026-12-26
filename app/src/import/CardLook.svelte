<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One card of the file as it will be studied, once imported as things
     are chosen: one that stays as it is here, as it is. The pictures of any
     other are still in the file. -->
<script lang="ts">
  import type { CardAs } from "../core/api";
  import Preview from "../editor/Preview.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import { Latest } from "./latest";
  import { plural } from "./words";

  const { flow, path, card, onclose }: { flow: ImportFlow; path: readonly string[]; card: string; onclose: () => void } = $props();
  let look = $state.raw<CardAs | null>(null);
  let read = $state(false);
  const latest = new Latest();

  $effect(() => {
    void flow.plan?.version;
    latest.run(
      flow.look(path, card),
      (found) => {
        look = found;
        read = true;
      },
      () => {
        look = null;
        read = true;
      },
    );
    return () => latest.cancel();
  });
</script>

<div class="look" data-card-look>
  <div class="head">
    <span>How this card will look</span>
    <button type="button" onclick={onclose}>Close</button>
  </div>
  {#if look}
    <div class="face">
      {#key look}
        <Preview card={{ kind: look.kind, front: look.front, back: look.back, extra: look.extra, choices: look.choices }} answered failedSays="Kata can't show this card before it's imported." />
      {/key}
    </div>
    {#if look.images > 0}
      <p data-look-images>{look.images === 1 ? "Its picture shows" : `Its ${plural(look.images, "picture")} show`} once it's imported.</p>
    {/if}
  {:else if read}
    <p>This card can't come in as things are chosen.</p>
  {/if}
</div>

<style>
  .look {
    width: min(100%, 40rem);
    padding: 0.25rem 1rem 1.25rem 3.25rem;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .head button {
    min-height: 2.25rem;
    padding: 0 0.25rem;
    border: 0;
    background: none;
    color: var(--ink);
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }

  .face {
    padding: 1rem 1.125rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
    overflow-wrap: anywhere;
  }

  /* Not here yet: the line below says so. */
  .face :global(img) {
    display: none;
  }

  p {
    margin: 0.625rem 0 0;
    color: var(--muted);
    font-size: 0.8125rem;
    line-height: 1.45;
  }

  :global(.app:not(.wide)) .look {
    padding-inline: 0.75rem;
  }

  :global(.app:not(.wide)) .head button {
    min-height: 2.75rem;
  }
</style>
