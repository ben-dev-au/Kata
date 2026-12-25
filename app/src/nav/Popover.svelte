<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A button that opens a small panel of controls below it. The panel stays
     as they are used; Escape, a press elsewhere, or focus moving on closes
     it. For a list of actions, see `Menu`. -->
<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  interface Props {
    /** The button's name, read out, and the panel's. */
    label: string;
    icon: IconName;
    word: string;
    /** What the button is known by in the page. */
    name: string;
    /** Shown on the button: how many are set. */
    count?: number;
    open?: boolean;
    children: Snippet;
  }

  let { label, icon, word, name, count = 0, open = $bindable(false), children }: Props = $props();
  let button: HTMLButtonElement;
  let wrapper: HTMLDivElement;
  let panel = $state<HTMLDivElement>();
  const id = $props.id();

  async function show() {
    open = true;
    await tick();
    panel?.focus({ preventScroll: true });
    panel?.scrollIntoView({ block: "nearest" });
  }

  function hide(refocus: boolean) {
    open = false;
    if (refocus) button.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || !open) return;
    event.stopPropagation();
    hide(true);
  }

  /** Focus that went nowhere (Safari gives a pressed button none) isn't focus moving on. */
  function onfocusout(event: FocusEvent) {
    if (open && event.relatedTarget instanceof Node && !wrapper.contains(event.relatedTarget)) hide(false);
  }

  function onpointerdown(event: PointerEvent) {
    if (open && !wrapper.contains(event.target as Node)) hide(false);
  }
</script>

<svelte:document {onpointerdown} />

<!-- svelte-ignore a11y_no_static_element_interactions (Escape closes the panel from any control in it) -->
<div class="wrap" bind:this={wrapper} {onfocusout} {onkeydown}>
  <button bind:this={button} class="open" aria-label={label} data-popover={name} aria-haspopup="dialog" aria-expanded={open} aria-controls={open ? `${id}-panel` : undefined} onclick={() => (open ? hide(true) : void show())}>
    <Icon name={icon} /><b>{word}</b>{#if count > 0}<span class="count" data-popover-count>{count}</span>{/if}<span class="caret"><Icon name="chevron" /></span>
  </button>
  {#if open}
    <div class="panel" id="{id}-panel" role="dialog" aria-label={label} tabindex="-1" bind:this={panel} data-popover-panel={name}>
      {@render children()}
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
  }

  .open {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-height: 2.125rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-size: 0.8125rem;
    cursor: pointer;
  }

  .open:hover {
    background: var(--select);
  }

  .open :global(.icon) {
    width: 0.9375rem;
    height: 0.9375rem;
  }

  .open > :global(.icon),
  .caret {
    color: var(--muted);
  }

  .caret {
    display: inline-flex;
    transform: rotate(90deg);
  }

  /* On a phone a bar of these has to fit one line. */
  :global(.app:not(.wide)) .caret {
    display: none;
  }

  :global(.app:not(.wide)) .open {
    padding: 0 0.6875rem;
  }

  b {
    font-weight: 600;
  }

  .count {
    display: grid;
    place-content: center;
    min-width: 1.25rem;
    height: 1.25rem;
    padding: 0 0.3rem;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font-size: 0.75rem;
    font-weight: 600;
  }

  .panel {
    position: absolute;
    inset-inline-start: 0;
    top: calc(100% + 0.375rem);
    z-index: 5;
    width: max-content;
    min-width: min(12rem, 100vw - 2.25rem);
    max-width: calc(100vw - 2.25rem);
    padding: 0.375rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
    scroll-margin-block: 1rem 5.5rem;
  }

  .panel:focus {
    outline: none;
  }
</style>
