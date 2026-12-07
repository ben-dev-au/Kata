<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- New: a deck or a collection. A plus, with its word on wide screens;
     a small menu of the two. -->
<script lang="ts" module>
  export type NewKind = "deck" | "collection";
</script>

<script lang="ts">
  import Menu from "../nav/Menu.svelte";

  interface Props {
    onchoose: (kind: NewKind, from: HTMLElement) => void;
  }

  const { onchoose }: Props = $props();
</script>

<Menu label="New" icon="plus" word="New">
  {#snippet items(hide, button)}
    <button
      role="menuitem"
      onclick={() => {
        hide(false);
        onchoose("deck", button);
      }}>New deck</button
    >
    <button
      role="menuitem"
      onclick={() => {
        hide(false);
        onchoose("collection", button);
      }}>New collection</button
    >
  {/snippet}
</Menu>
