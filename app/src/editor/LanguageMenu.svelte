<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The languages a code block can be in, below the button that asked.
     Arrow keys move; Escape, or focus leaving, closes it. -->
<script lang="ts">
  import { LANGUAGE_CHOICES, chosenLanguage } from "./code-blocks";

  interface Props {
    anchor: HTMLElement;
    /** The block's language as its fence says it. */
    info: string;
    onchoose: (id: string) => void;
    onclose: () => void;
  }

  const { anchor, info, onchoose, onclose }: Props = $props();
  const chosen = $derived(chosenLanguage(info));
  const place = $derived.by(() => {
    const rect = anchor.getBoundingClientRect();
    return { top: rect.bottom + 6, left: Math.max(8, Math.min(rect.left, window.innerWidth - 248)) };
  });
  let menu: HTMLDivElement;

  $effect(() => {
    (menu.querySelector<HTMLButtonElement>("[aria-checked=true]") ?? menu.querySelector("button"))?.focus();
  });

  function onkeydown(event: KeyboardEvent) {
    const buttons = [...menu.querySelectorAll<HTMLButtonElement>("button")];
    const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onclose();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      buttons[(at + step + buttons.length) % buttons.length]?.focus();
    }
  }

  function onfocusout(event: FocusEvent) {
    if (!menu.contains(event.relatedTarget as Node | null)) {
      onclose();
    }
  }
</script>

<div class="menu" role="menu" aria-label="Code language" tabindex="-1" style:top="{place.top}px" style:left="{place.left}px" bind:this={menu} {onkeydown} {onfocusout}>
  {#each LANGUAGE_CHOICES as item (item.id)}
    <button role="menuitemradio" aria-checked={item.id === chosen} data-language={item.id} onclick={() => onchoose(item.id)}>{item.name}</button>
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 20;
    display: grid;
    width: 15rem;
    max-height: min(22rem, 60vh);
    overflow-y: auto;
    padding: 0.375rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
  }

  button {
    min-height: 2.5rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: calc(var(--radius) - 2px);
    background: none;
    color: var(--ink);
    text-align: start;
    cursor: pointer;
  }

  button:hover,
  button:focus-visible {
    background: var(--select);
  }

  [aria-checked="true"] {
    font-weight: 600;
  }
</style>
