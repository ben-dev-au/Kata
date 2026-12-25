<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How Home sorts decks (decision 120). -->
<script lang="ts">
  import type { IconName } from "../nav/Icon.svelte";
  import SortBar from "../nav/SortBar.svelte";
  import { SORT_KEYS, type SortChoice, type SortKey, type SortKind } from "./sort";

  interface Props {
    choice: SortChoice;
    onchange: (choice: SortChoice) => void;
  }

  const { choice, onchange }: Props = $props();
  const GROUPS: readonly (readonly [SortKind, string])[] = [
    ["count", "Counts"],
    ["share", "Progress"],
    ["date", "Dates"],
    ["text", "Name"],
  ];
  const KIND_ICON: Record<SortKind, IconName> = { count: "count", share: "share", date: "date", text: "text" };
  const keys = Object.entries(SORT_KEYS) as [SortKey, (typeof SORT_KEYS)[SortKey]][];
  const groups = GROUPS.map(([kind, head]) => ({ head, keys: keys.filter(([, k]) => k.kind === kind).map(([key, k]) => ({ key, label: k.label, icon: KIND_ICON[kind] })) }));
  const info = $derived(SORT_KEYS[choice.key]);
  const usual = $derived(choice.way === "usual");
  const way = $derived({ now: info.ways[usual ? 0 : 1], other: info.ways[usual ? 1 : 0], rising: info.rising === usual });
</script>

<SortBar label="Sort decks" {groups} chosen={choice.key} {way} onkey={(key) => onchange({ key, way: "usual" })} onturn={() => onchange({ key: choice.key, way: usual ? "reversed" : "usual" })} />
