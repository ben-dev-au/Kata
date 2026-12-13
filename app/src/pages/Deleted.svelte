<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Recently deleted (decision 122): each delete for 30 days, newest first,
     and Restore to bring back all it took. -->
<script lang="ts">
  import { KEPT_DAYS, type Deleted } from "../core/api";
  import { deletedWhen, holds } from "../home/kept";
  import { useApp } from "../nav/context";
  import type { Params } from "../nav/router.svelte";
  import Kept, { type KeptRow } from "./Kept.svelte";
  import PageHead from "./PageHead.svelte";

  // Every opened page is given its params; this one needs none.
  // eslint-disable-next-line @typescript-eslint/no-unused-vars -- the prop is declared, not used
  const { params: _params }: { params: Params } = $props();
  const { library } = useApp();
  let list = $state.raw<readonly Deleted[] | null>(null);
  let failed = $state(false);
  let now = $state(Date.now());

  $effect(() => {
    void library.changes;
    library.core.recentlyDeleted().then(
      (found) => {
        list = found;
        now = Date.now();
        failed = false;
      },
      () => (failed = true),
    );
  });

  const KINDS = { deck: "Deck", collection: "Collection", card: "Card" } as const;
  const rows: KeptRow[] = $derived(
    (list ?? []).map((d) => ({
      key: `${d.what.kind}/${d.what.id}/${String(d.at)}`,
      name: d.name,
      detail: `${KINDS[d.what.kind]}. ${d.what.kind === "card" ? "" : `${holds(d.what, d.decks, d.cards)}. `}${deletedWhen(d.at, now, KEPT_DAYS)}`,
      restore: async () => {
        await library.core.restoreDeleted(d.what);
        await library.settle();
      },
    })),
  );
</script>

<PageHead title="Recently deleted" sub="Kept for {KEPT_DAYS} days, then gone for good." back />
{#if failed}
  <p class="problem" role="alert">Kata couldn't read what was deleted. Try again soon.</p>
{:else if list !== null}
  <Kept {rows} empty="Nothing deleted in the last {KEPT_DAYS} days." />
{/if}

<style>
  .problem {
    color: var(--danger);
  }
</style>
