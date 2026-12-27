<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The picture's tools: over the card on a wide screen, and at the bottom
     on a phone, where a thumb is. -->
<script lang="ts">
  import Icon, { type IconName } from "../nav/Icon.svelte";
  import { useApp } from "../nav/context";
  import { aboveKeyboard } from "./dock.svelte";
  import type { PictureDesk } from "./picture-desk.svelte";
  import type { PictureEdit } from "./picture-edit.svelte";

  interface Props {
    edit: PictureEdit;
    desk: PictureDesk;
    /** Take back the last change, asking first when something studied would go. */
    onundo: () => void;
    /** Choose another picture; left out where the build keeps no files. */
    onpick?: (() => void) | undefined;
    /** A field is in use: on a phone its own tools show instead. */
    away: boolean;
  }

  const { edit, desk, onundo, onpick, away }: Props = $props();
  const { motion } = useApp();
  const dock = aboveKeyboard();
  let height = $state(0);
  const near = $derived(desk.view.z > 1);
  const id = $props.id();

  /** With Zoom in use, keys look around. */
  function look(event: KeyboardEvent) {
    if (!event.metaKey && !event.ctrlKey && !event.altKey && desk.key(event.key, motion.reduced)) {
      event.preventDefault();
    }
  }
</script>

{#snippet tool(icon: IconName, words: string, act: () => void, pressed?: boolean, onkeydown?: (event: KeyboardEvent) => void)}
  <button type="button" aria-pressed={pressed} aria-disabled={icon === "undo" && !edit.canUndo ? "true" : undefined} aria-describedby={onkeydown && near ? `${id}-keys` : undefined} onclick={act} {onkeydown}><Icon name={icon} />{words}</button>
{/snippet}

{#if edit.image}
  <div class="room" class:away style:height="{dock.inset + height}px" aria-hidden="true"></div>
  <div class="tools" class:away role="group" aria-label="Picture tools" data-picture-tools bind:offsetHeight={height} style:--dock="{dock.inset}px">
    {@render tool("box", "Box", () => (desk.draws = "rect"), desk.draws === "rect")}
    {@render tool("oval", "Oval", () => (desk.draws = "ellipse"), desk.draws === "ellipse")}
    {@render tool("undo", "Undo", onundo)}
    {@render tool("zoom", near ? "Whole picture" : "Zoom in", () => desk.zoom(edit, motion.reduced), undefined, look)}
    <span class="unseen" id="{id}-keys">Arrow keys move the picture.</span>
    {#if onpick}<span class="change">{@render tool("picture", "Change picture", onpick)}</span>{/if}
  </div>
{/if}

<style>
  .tools {
    display: inline-flex;
    justify-self: start;
    gap: 0.125rem;
    padding: 0.25rem;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  button {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
    min-height: 2.5rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }

  button[aria-pressed="true"] {
    background: var(--select);
    font-weight: 600;
  }

  button[aria-disabled] {
    color: var(--muted);
    opacity: 0.55;
    cursor: default;
  }

  .unseen {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  .room {
    display: none;
  }

  /* Beneath everything, so the page's end can scroll up clear of the tools. */
  :global(.app:not(.wide)) .room {
    display: block;
    order: 1;
  }

  :global(.app:not(.wide)) .tools {
    position: fixed;
    inset-inline: 0;
    bottom: var(--dock);
    z-index: 20;
    display: flex;
    justify-self: stretch;
    justify-content: space-between;
    padding: 0.375rem 0.5rem;
    border-radius: 0;
    box-shadow: 0 -1px 0 var(--line);
  }

  :global(.app:not(.wide)) button {
    min-height: 2.75rem;
    padding: 0 0.625rem;
  }

  /* A phone's is by the picture. */
  :global(.app:not(.wide)) .change,
  :global(.app:not(.wide)) .away {
    display: none;
  }
</style>
