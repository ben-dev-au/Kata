<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- New: a deck or a collection. A plus, with its word on wide screens;
     a small menu of the two. -->
<script lang="ts" module>
  export type NewKind = "deck" | "collection";
</script>

<script lang="ts">
  import { tick } from "svelte";
  import Icon from "../nav/Icon.svelte";

  interface Props {
    onchoose: (kind: NewKind, from: HTMLElement) => void;
  }

  const { onchoose }: Props = $props();
  let open = $state(false);
  let button: HTMLButtonElement;
  let menu: HTMLDivElement | undefined = $state();
  let wrapper: HTMLDivElement;
  const id = $props.id();

  async function show() {
    open = true;
    await tick();
    menu?.querySelector("button")?.focus();
  }

  function hide(refocus: boolean) {
    open = false;
    if (refocus) {
      button.focus();
    }
  }

  function choose(kind: NewKind) {
    hide(false);
    onchoose(kind, button);
  }

  function onkeydown(event: KeyboardEvent) {
    const items = [...(menu?.querySelectorAll("button") ?? [])];
    const at = items.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "Escape") {
      event.stopPropagation();
      hide(true);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      items[(at + step + items.length) % items.length]?.focus();
    }
  }

  /** Close once focus leaves both the menu and its button. */
  function onfocusout(event: FocusEvent) {
    if (open && !wrapper.contains(event.relatedTarget as Node | null)) {
      hide(false);
    }
  }
</script>

<div class="new" bind:this={wrapper} {onfocusout}>
  <button
    bind:this={button}
    class="open"
    aria-label="New"
    aria-haspopup="menu"
    aria-expanded={open}
    aria-controls={open ? `${id}-menu` : undefined}
    onmousedown={(event) => {
      // Pressing it would otherwise move focus off the menu first: Safari
      // gives a pressed button no focus, so the menu would close, and this
      // click open it again.
      event.preventDefault();
    }}
    onclick={() => (open ? hide(true) : void show())}
  >
    <Icon name="plus" /><span class="word">New</span>
  </button>
  {#if open}
    <div class="menu" id="{id}-menu" role="menu" tabindex="-1" bind:this={menu} {onkeydown}>
      <button role="menuitem" onclick={() => choose("deck")}>New deck</button>
      <button role="menuitem" onclick={() => choose("collection")}>New collection</button>
    </div>
  {/if}
</div>

<style>
  .new {
    position: relative;
    flex: none;
  }

  .open {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 0.375rem;
    min-width: 2.75rem;
    min-height: 2.75rem;
    padding: 0;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    font-size: 0.9375rem;
    cursor: pointer;
  }

  .word {
    display: none;
  }

  :global(.wide) .open {
    padding: 0 1.125rem 0 0.875rem;
  }

  :global(.wide) .word {
    display: inline;
  }

  .menu {
    position: absolute;
    inset-inline-end: 0;
    top: calc(100% + 0.375rem);
    z-index: 5;
    display: grid;
    min-width: 12rem;
    padding: 0.375rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
  }

  .menu button {
    min-height: 2.75rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: calc(var(--radius) - 2px);
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
    text-align: start;
    cursor: pointer;
  }

  .menu button:hover,
  .menu button:focus-visible {
    background: var(--select);
    outline: none;
  }
</style>
