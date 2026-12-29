<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What one cell of the import's table is set by. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import CollectionMenu from "./CollectionMenu.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import KindMenu from "./KindMenu.svelte";
  import { COLUMN_WORDS, type OpenMenu } from "./menu";
  import { rowAt } from "./choices";
  import Pop from "./Pop.svelte";
  import { plural } from "./words";
  import TagMenu from "./TagMenu.svelte";
  import TextMenu from "./TextMenu.svelte";

  interface Props {
    flow: ImportFlow;
    plan: ImportPlan;
    menu: OpenMenu;
    onclose: () => void;
    /** Shows a source type's fields. */
    ontype: (id: string) => void;
  }

  const { flow, plan, menu, onclose, ontype }: Props = $props();

  /** What of a deck's cards a choice here doesn't reach. */
  const stays = $derived.by(() => {
    const row = menu.card === null ? rowAt(plan.rows, menu.ref.path) : undefined;
    if (row === undefined) return "";
    if (menu.column === "collection") return row.fresh < row.total ? "Cards already here stay where they are. This is for new ones." : "";
    return row.takes < row.total ? `For the ${plural(row.takes, "card")} this import can write. The rest stay as they are here.` : "";
  });
</script>

<Pop title={COLUMN_WORDS[menu.column]} sub={menu.name} name={menu.column} from={menu.from} problem={flow.problem} {onclose}>
  {#snippet children(done)}
    {#if menu.column === "collection"}
      <CollectionMenu {flow} {plan} {menu} {done} />
    {:else if menu.column === "kind"}
      <KindMenu {flow} {plan} {menu} {done} {ontype} />
    {:else if menu.column === "text"}
      <TextMenu {flow} {plan} {menu} {done} />
    {:else}
      <TagMenu {flow} {plan} {menu} />
    {/if}
    {#if stays !== ""}<p class="note" data-stays>{stays}</p>{/if}
  {/snippet}
</Pop>
