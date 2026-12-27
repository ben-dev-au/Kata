<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Every question a picture card's boxes make, each with its part's name.
     The one chosen can be joined to another, or its boxes separated. Then
     what asks nothing: labels, plain covers, and boxes that can't be read. -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";
  import type { EditBox, PictureEdit } from "./picture-edit.svelte";

  interface Props {
    edit: PictureEdit;
    /** The question waiting for another to be joined to it. */
    joining: number | null;
    onchoose: (number: number) => void;
    onjoin: (number: number) => void;
    /** Give each of a question's boxes one of its own. */
    onseparate: (number: number) => void;
    onremove: (number: number) => void;
    onremovebox: (id: number) => void;
    /** A name is being typed, or no longer is. */
    ontyping: (typing: boolean) => void;
  }

  const { edit, joining, onchoose, onjoin, onseparate, onremove, onremovebox, ontyping }: Props = $props();
  let list = $state<HTMLElement>();
  const chosen = $derived(edit.boxes.find((b) => b.id === edit.selected)?.box.numbers ?? []);

  /** Typing a name chooses its box, so it's seen which part it is; one of its own already chosen stays. */
  function named(boxes: readonly EditBox[]) {
    ontyping(true);
    if (joining === null && !boxes.some((b) => b.id === edit.selected)) {
      edit.selected = boxes[0]?.id ?? null;
    }
  }

  /** Enter goes to the next name, as down a list. */
  function next(event: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    if (event.key !== "Enter" || event.metaKey || event.ctrlKey || event.isComposing) {
      return;
    }
    event.preventDefault();
    const names = [...(list?.querySelectorAll<HTMLInputElement>("input") ?? [])];
    const after = names[names.indexOf(event.currentTarget) + 1];
    if (after) {
      after.focus();
    } else {
      event.currentTarget.blur();
    }
  }
</script>

<div class="questions" bind:this={list} data-picture-questions>
  <p class="cap">Questions: {edit.questions.length}</p>
  {#if edit.questions.length > 0}
    <ul>
      {#each edit.questions as { number, name, boxes } (number)}
        {@const on = chosen.includes(number)}
        <li class:on data-question={number}>
          <div class="row">
            <button type="button" class="number" data-number aria-pressed={on} aria-label={joining !== null && joining !== number ? `Join question ${String(number)} to ${String(joining)}` : `Question ${String(number)}`} onclick={() => onchoose(number)}
              >{number}</button
            >
            <input
              value={name}
              dir="auto"
              placeholder="Name (you can leave it)"
              aria-label="Name of question {number}"
              autocomplete="off"
              oninput={(e) => edit.name(number, e.currentTarget.value)}
              onfocus={() => named(boxes)}
              onblur={() => ontyping(false)}
              onkeydown={next}
            />
            {#if boxes.length > 1}<span class="many">{boxes.length} boxes</span>{/if}
            <button type="button" class="remove" data-remove aria-label="Remove question {number}" onclick={() => onremove(number)}><Icon name="close" /></button>
          </div>
          {#if on && joining === null && (edit.questions.length > 1 || boxes.length > 1)}
            <div class="row acts">
              {#if edit.questions.length > 1}<button type="button" class="act" data-join onclick={() => onjoin(number)}>Join with another</button>{/if}
              {#if boxes.length > 1}<button type="button" class="act" onclick={() => onseparate(number)}>Separate its boxes</button>{/if}
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
  {#if edit.loose.length > 0}
    <p class="cap apart">Not asked: {edit.loose.length}</p>
    <ul>
      {#each edit.loose as { id, box } (id)}
        <li class:on={id === edit.selected}>
          <div class="row">
            {#if box.form === "text"}
              <input value={box.name} dir="auto" aria-label="Words of a label" autocomplete="off" oninput={(e) => edit.nameLoose(id, e.currentTarget.value)} onfocus={() => ((edit.selected = id), ontyping(true))} onblur={() => ontyping(false)} onkeydown={next} />
            {:else}
              <button type="button" class="act cover" onclick={() => (edit.selected = id)}>A cover</button>
            {/if}
            <button type="button" class="remove" data-remove aria-label={box.form === "text" ? `Remove the label ${box.name}` : "Remove this cover"} onclick={() => onremovebox(id)}><Icon name="close" /></button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
  {#if edit.broken.length > 0}
    <div class="broken" data-broken-boxes>
      <p>{edit.broken.length === 1 ? "A box can't be read, so it asks nothing:" : `${String(edit.broken.length)} boxes can't be read, so they ask nothing:`}</p>
      {#each edit.broken as text, i (i)}<code>{text}</code>{/each}
      <button type="button" class="act" onclick={() => edit.dropBroken()}>{edit.broken.length === 1 ? "Take it out" : "Take them out"}</button>
    </div>
  {/if}
</div>

<style>
  .questions {
    min-width: 0;
    padding-top: 1rem;
    border-top: 1.5px solid var(--danger);
  }

  @container (min-width: 42rem) {
    .questions {
      padding-top: 0;
      border-top: 0;
    }
  }

  .cap {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .apart {
    margin-top: 1rem;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    padding: 0 0.25rem;
    border-bottom: 1px solid var(--rule);
  }

  li:last-child {
    border-bottom: 0;
  }

  .on {
    border-radius: 6px;
    background: var(--sunk);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
  }

  .acts {
    flex-wrap: wrap;
    gap: 0 1rem;
    min-height: 0;
    padding: 0 0.25rem 0.25rem;
  }

  .number {
    position: relative;
    flex: none;
    min-width: 1.625rem;
    height: 1.625rem;
    padding: 0 0.25rem;
    border: 0;
    border-radius: 4px;
    background: var(--picture-cover);
    color: var(--picture-ink);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }

  /* Pressed as easily as the row is high. */
  .number::after {
    content: "";
    position: absolute;
    inset: -0.5625rem -0.25rem;
  }

  .on .number {
    background: var(--action);
    color: var(--action-ink);
  }

  input {
    flex: 1;
    min-width: 0;
    min-height: 2.5rem;
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
  }

  input::placeholder {
    color: var(--muted);
    opacity: 1;
  }

  .many {
    flex: none;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .remove {
    flex: none;
    display: grid;
    place-items: center;
    width: 2.5rem;
    height: 2.5rem;
    padding: 0;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }

  .remove:hover {
    background: var(--select);
    color: var(--ink);
  }

  .act {
    min-height: 2.25rem;
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.875rem;
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }

  .cover {
    flex: 1;
    text-align: start;
    text-decoration: none;
  }

  .broken {
    margin-top: 1rem;
    padding: 0.5rem 0.75rem;
    border-radius: var(--radius);
    box-shadow: inset 3px 0 0 var(--danger);
    font-size: 0.875rem;
  }

  .broken p {
    margin: 0 0 0.25rem;
  }

  code {
    display: block;
    font-family: var(--font-mono);
    font-size: 0.75rem;
    overflow-wrap: anywhere;
  }
</style>
