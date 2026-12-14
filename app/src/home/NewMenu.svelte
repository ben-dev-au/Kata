<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- New: a deck or a collection, or cards from a file. A plus, with its
     word on wide screens; a small menu of the three. -->
<script lang="ts" module>
  export type NewKind = "deck" | "collection" | "import";
</script>

<script lang="ts">
  import Menu from "../nav/Menu.svelte";

  interface Props {
    onchoose: (kind: NewKind, from: HTMLElement) => void;
  }

  const { onchoose }: Props = $props();
</script>

<Menu label="New" icon="plus" word="New" name="new">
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
    <button
      role="menuitem"
      data-new-import
      onclick={() => {
        hide(false);
        onchoose("import", button);
      }}>Import…</button
    >
  {/snippet}
</Menu>
