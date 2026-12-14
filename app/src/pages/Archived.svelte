<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Archived (decisions 113 and 118): what was archived, kept with its history, and
     Restore to bring it back to Home. -->
<script lang="ts">
  import type { Archived } from "../core/api";
  import { holds } from "../home/kept";
  import { useApp } from "../nav/context";
  import type { Params } from "../nav/router.svelte";
  import Kept, { type KeptRow } from "./Kept.svelte";
  import PageHead from "./PageHead.svelte";

  // Every opened page is given its params; this one needs none.
  // eslint-disable-next-line @typescript-eslint/no-unused-vars -- the prop is declared, not used
  const { params: _params }: { params: Params } = $props();
  const { library } = useApp();
  let list = $state.raw<readonly Archived[] | null>(null);
  let failed = $state(false);
  /** Reads started: only the latest may land, so one from before a restore can't bring its row back. */
  let reads = 0;

  $effect(() => {
    void library.changes;
    const read = ++reads;
    library.core.archived().then(
      (found) => {
        if (read !== reads) return;
        list = found;
        failed = false;
      },
      () => {
        if (read === reads) failed = true;
      },
    );
  });

  const rows: KeptRow[] = $derived(
    (list ?? []).map((a) => ({
      key: `${a.what.kind}/${a.what.id}`,
      name: a.name,
      detail: `${a.what.kind === "collection" ? "Collection" : "Deck"}. ${holds(a.what, a.decks, a.cards)}`,
      restore: async () => {
        await library.core.setArchived(a.what.kind === "collection" ? "collection" : "deck", a.what.id, false);
        await library.settle();
      },
    })),
  );
</script>

<PageHead title="Archived" sub="Out of Home and today's reviews, with their history kept." back />
{#if failed}
  <p class="problem" role="alert">Kata couldn't read what's archived. Try again soon.</p>
{:else if list !== null}
  <Kept {rows} empty="Nothing archived." />
{/if}

<style>
  .problem {
    color: var(--danger);
  }
</style>
