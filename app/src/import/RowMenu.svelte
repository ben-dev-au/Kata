<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What one cell of the import's table is set by: beside the cell on a
     wide screen, a sheet from the foot of a phone. -->
<script lang="ts">
  import { onMount } from "svelte";
  import type { ImportPlan } from "../core/api";
  import { keyboardInset } from "../editor/phone-input";
  import CollectionMenu from "./CollectionMenu.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import KindMenu from "./KindMenu.svelte";
  import { COLUMN_WORDS, type OpenMenu } from "./menu";
  import { rowAt } from "./choices";
  import { plural } from "./words";
  import TagMenu from "./TagMenu.svelte";
  import TextMenu from "./TextMenu.svelte";

  const { flow, plan, menu, onclose }: { flow: ImportFlow; plan: ImportPlan; menu: OpenMenu; onclose: () => void } = $props();
  const id = $props.id();
  /** Clear of the window's edges, and of the cell, in px. */
  const EDGE = 8;
  const GAP = 6;
  let dialog: HTMLDialogElement;
  let title: HTMLElement;
  let left = $state(0);
  let top = $state(0);
  let keyboard = $state(0);
  /** The press began on the ground outside: one that began in the menu, selecting words, may end there. */
  let outside = false;

  /** Under the cell, or over it where there's no room below. */
  function place() {
    const cell = menu.from.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = dialog;
    left = Math.max(EDGE, Math.min(cell.left, window.innerWidth - width - EDGE));
    const under = cell.bottom + GAP;
    const over = cell.top - GAP - height;
    const lowest = Math.max(EDGE, window.innerHeight - height - EDGE);
    top = under <= lowest ? under : over >= EDGE ? over : lowest;
    if (window.visualViewport) keyboard = keyboardInset(window.innerHeight, window.visualViewport);
  }

  onMount(() => {
    // On a phone, a field in focus would bring up the keyboard over the choices.
    title.autofocus = dialog.closest(".app.wide") === null;
    dialog.showModal();
    place();
    const sized = new ResizeObserver(place);
    sized.observe(dialog);
    window.addEventListener("resize", place);
    window.visualViewport?.addEventListener("resize", place);
    return () => {
      sized.disconnect();
      window.removeEventListener("resize", place);
      window.visualViewport?.removeEventListener("resize", place);
    };
  });

  function closed() {
    menu.from.focus({ preventScroll: true });
    onclose();
  }

  const done = () => dialog.close();

  /** What of a deck's cards a choice here doesn't reach. */
  const stays = $derived.by(() => {
    const row = menu.card === null ? rowAt(plan.rows, menu.ref.path) : undefined;
    if (row === undefined) return "";
    if (menu.column === "collection") return row.fresh < row.total ? "Cards already here stay where they are. This is for new ones." : "";
    return row.takes < row.total ? `For the ${plural(row.takes, "card")} this import can write. The rest stay as they are here.` : "";
  });
</script>

<!-- A press on the ground outside closes it, as Escape does. -->
<dialog bind:this={dialog} aria-labelledby="{id}-title" onclose={closed} onpointerdown={(e) => (outside = e.target === dialog)} onclick={(e) => e.target === dialog && outside && done()} data-row-menu={menu.column} style:--left="{left}px" style:--top="{top}px" style:--keyboard="{keyboard}px">
  <div class="body">
    <h3 bind:this={title} id="{id}-title" tabindex="-1"><b>{COLUMN_WORDS[menu.column]}</b> <span dir="auto">{menu.name}</span></h3>
    {#if menu.column === "collection"}
      <CollectionMenu {flow} {plan} {menu} {done} />
    {:else if menu.column === "kind"}
      <KindMenu {flow} {plan} {menu} {done} />
    {:else if menu.column === "text"}
      <TextMenu {flow} {plan} {menu} {done} />
    {:else}
      <TagMenu {flow} {plan} {menu} />
    {/if}
    {#if stays !== ""}<p class="note" data-stays>{stays}</p>{/if}
    {#if flow.problem}<p class="problem" role="alert">{flow.problem}</p>{/if}
    <button type="button" class="close" onclick={done}>Done</button>
  </div>
</dialog>

<style>
  dialog {
    position: fixed;
    inset: var(--top) auto auto var(--left);
    width: 18.5rem;
    max-width: calc(100vw - 1rem);
    max-height: calc(100dvh - 1rem);
    margin: 0;
    padding: 0;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    color: var(--ink);
    box-shadow: var(--shadow-raised);
    font-size: 0.875rem;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  dialog::backdrop {
    background: none;
  }

  .body {
    padding: 0.375rem;
  }

  h3 {
    display: flex;
    gap: 0.5rem;
    margin: 0;
    padding: 0.375rem 0.625rem;
    font-size: inherit;
    font-weight: 400;
  }

  h3:focus {
    outline: none;
  }

  h3 b {
    flex: none;
  }

  h3 span {
    overflow: hidden;
    color: var(--muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .problem {
    margin: 0.375rem 0.625rem;
    color: var(--danger);
    line-height: 1.4;
  }

  /* What the menus share. */
  .body :global(.group) {
    margin: 0.375rem 0.625rem 0.125rem;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 600;
  }

  .body :global(.note) {
    margin: 0.25rem 0.625rem 0.375rem;
    color: var(--muted);
    font-size: 0.8125rem;
    line-height: 1.4;
  }

  .body :global(form) {
    display: flex;
    gap: 0.375rem;
    padding: 0.5rem 0.625rem;
  }

  .body :global(form input) {
    flex: 1;
    min-width: 0;
    min-height: 2.25rem;
    padding: 0 0.625rem;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--bg);
    color: var(--ink);
    font: inherit;
  }

  .body :global(form button) {
    min-height: 2.25rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    font-weight: 600;
    cursor: pointer;
  }

  /* Escape, or a press outside, closes it beside a cell; a sheet says how. */
  .close {
    display: none;
  }

  :global(.app:not(.wide)) dialog {
    inset: auto 0 var(--keyboard) 0;
    width: auto;
    max-width: none;
    max-height: min(75dvh, calc(100dvh - var(--keyboard) - 1rem));
    border-radius: 16px 16px 0 0;
    font-size: 0.9375rem;
  }

  :global(.app:not(.wide)) dialog::backdrop {
    background: var(--scrim);
  }

  :global(.app:not(.wide)) .body {
    padding: 0.75rem 0.75rem calc(0.75rem + env(safe-area-inset-bottom));
  }

  :global(.app:not(.wide)) .body :global(form input),
  :global(.app:not(.wide)) .body :global(form button) {
    min-height: 2.75rem;
  }

  /* 16px or more: the phone zooms the page into a smaller field. */
  :global(.app:not(.wide)) .body :global(form input),
  :global(.app:not(.wide)) .body :global(select) {
    font-size: max(1rem, 16px);
  }

  :global(.app:not(.wide)) .close {
    display: block;
    width: 100%;
    min-height: 2.75rem;
    margin-top: 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font-weight: 600;
    cursor: pointer;
  }
</style>
