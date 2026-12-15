<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A round button that opens a small menu below it. Arrow keys move
     through the items; Escape, or focus leaving, closes it. -->
<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  interface Props {
    /** The button's name, read out. */
    label: string;
    icon: IconName;
    /** A word beside the icon on wide screens. */
    word?: string;
    /** The items: each a `role="menuitem"` button. `hide` closes the menu; `button` is the one that opened it. */
    items: Snippet<[hide: (refocus: boolean) => void, button: HTMLButtonElement]>;
    /** In place of the round icon button: what the button shows, unstyled, and the menu opens from its start edge. */
    trigger?: Snippet;
    /** What the button is known by when drawn again, for a page it opens to give focus back to. */
    name?: string;
  }

  const { label, icon, word, items, trigger, name }: Props = $props();
  let open = $state(false);
  let button = $state<HTMLButtonElement>();
  let menu: HTMLDivElement | undefined = $state();
  let wrapper: HTMLDivElement;
  const id = $props.id();

  async function show() {
    open = true;
    await tick();
    menu?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
  }

  function hide(refocus: boolean) {
    open = false;
    if (refocus) {
      button?.focus();
    }
  }

  function onkeydown(event: KeyboardEvent) {
    const items = [...(menu?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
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

<div class="wrap" bind:this={wrapper} {onfocusout}>
  <button
    bind:this={button}
    class={trigger ? "plain" : "open"}
    aria-label={label}
    data-menu={name}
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
    {#if trigger}{@render trigger()}{:else}<Icon name={icon} />{#if word}<span class="word">{word}</span>{/if}{/if}
  </button>
  {#if open && button}
    <div class="menu" class:from-start={trigger !== undefined} id="{id}-menu" role="menu" tabindex="-1" bind:this={menu} {onkeydown}>
      {@render items(hide, button)}
    </div>
  {/if}
</div>

<style>
  .wrap {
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

  .plain {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    min-height: inherit;
    padding: inherit;
    border: 0;
    border-radius: inherit;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }

  .word {
    display: none;
  }

  :global(.wide) .open:has(.word) {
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

  .menu.from-start {
    inset-inline: 0 auto;
  }

  .menu :global(button) {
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

  .menu :global(button:disabled) {
    color: var(--muted);
    cursor: default;
  }

  .menu :global(button:not(:disabled):hover),
  .menu :global(button:focus-visible) {
    background: var(--select);
    outline: none;
  }
</style>
