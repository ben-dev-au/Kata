<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Images no card uses, on this device: how many and their size, and
     Remove. Removing frees room here; the shared folder lets them go once
     no device has used them for 30 days. -->
<script lang="ts">
  import type { UnusedImages } from "../core/api";
  import { useApp } from "../nav/context";
  import { sizeWords } from "./words";

  const { library } = useApp();
  let unused = $state.raw<UnusedImages | null>(null);
  let freed = $state<number | null>(null);
  let busy = $state(false);
  let problem = $state<string | null>(null);
  // The count's own failure, cleared when it next reads.
  let uncounted = $state(false);
  // Each count asked for: only the latest one's answer is shown, so a
  // slow count started before a removal never shows the images again.
  let counts = 0;

  $effect(() => {
    void library.changes;
    const asked = ++counts;
    library.core.unusedMedia().then(
      (found) => {
        if (asked !== counts) return;
        unused = found;
        uncounted = false;
      },
      () => {
        if (asked === counts) uncounted = true;
      },
    );
  });

  async function remove() {
    if (busy) return;
    busy = true;
    problem = null;
    try {
      freed = await library.core.removeUnused();
      // Every unused image went: shown as gone even if the count after fails.
      unused = { count: 0, bytes: 0 };
    } catch {
      problem = "Kata couldn't remove them. Try again.";
      busy = false;
      return;
    }
    // Removed: only the count after can fail now, and says so as its own.
    // Counts asked for before it no longer show; had it failed, they would.
    const asked = ++counts;
    try {
      const found = await library.core.unusedMedia();
      if (asked === counts) {
        unused = found;
        uncounted = false;
      }
    } catch {
      if (asked === counts) uncounted = true;
    } finally {
      busy = false;
    }
  }
</script>

<section aria-labelledby="images-heading">
  <h2 id="images-heading" class="section">Images</h2>
  {#if unused}
    <div class="row">
      <p data-unused>
        {#if unused.count > 0}
          {unused.count === 1 ? "1 image" : `${String(unused.count)} images`} no card uses, {sizeWords(unused.bytes)}.
        {:else if freed !== null}
          Removed {sizeWords(freed)}. Every image left is used by a card, or was added in the last day.
        {:else}
          Every image is used by a card, or was added in the last day.
        {/if}
      </p>
      {#if unused.count > 0}
        <button class="pill" disabled={busy} onclick={remove}>Remove</button>
      {/if}
    </div>
    {#if unused.count > 0}<p class="note">Removes them from this device. A rewind to before they went unused can't bring them back.</p>{/if}
  {/if}
  {#if uncounted}<p class="note problem" role="alert">Kata couldn't count the images no card uses.</p>{/if}
  {#if problem}<p class="note problem" role="alert">{problem}</p>{/if}
</section>

<style>
  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  p {
    margin: 0;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 0.75rem;
    min-height: 3.5rem;
    padding: 0.5rem 0.75rem 0.5rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .note {
    margin-top: 0.375rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .problem {
    color: var(--danger);
  }
</style>
