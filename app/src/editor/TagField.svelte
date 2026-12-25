<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A card's tags: each with a cross, a field to type one in, and tags
     already in use offered to press while it is open. -->
<script lang="ts">
  import { MAX_TAG } from "../core/api";
  import { useApp } from "../nav/context";
  import Icon from "../nav/Icon.svelte";
  import { endsTag, offeredTags, typedTags, withTags } from "./tags";

  interface Props {
    tags: readonly string[];
    /** The card's deck: with nothing typed, its tags are the ones offered. */
    deck: string;
    onchange: (tags: readonly string[]) => void;
    /** Cmd+Enter, as in the card's other fields. */
    onsave: () => void;
  }

  /** The most tags offered at once. */
  const MOST = 6;
  /** Shortcuts that work on the text itself; any other acts on the card, so what is typed goes in first. */
  const ON_TEXT = new Set(["a", "c", "v", "x", "z", "arrowleft", "arrowright", "backspace"]);

  const { tags, deck, onchange, onsave }: Props = $props();
  const { library } = useApp();
  const id = $props.id();
  let text = $state("");
  let inside = $state(false);
  let tooLong = $state(false);
  let here = $state.raw<readonly string[]>([]);
  let everywhere = $state.raw<readonly string[]>([]);
  let input: HTMLInputElement;
  let reads = 0;

  $effect(() => {
    void library.changes;
    const from = deck;
    if (!inside) return;
    const read = ++reads;
    Promise.all([library.core.tagsUsed(from), library.core.tagsUsed(null)]).then(
      ([inDeck, all]) => {
        if (read === reads) [here, everywhere] = [inDeck, all];
      },
      // Nothing is offered: a tag can still be typed.
      () => undefined,
    );
  });

  const offered = $derived(inside ? offeredTags(text.trim() === "" ? here : everywhere, tags, text, MOST) : []);

  function add(more: readonly string[]) {
    const next = withTags(tags, more);
    if (next.length > tags.length) onchange(next);
  }

  /** Take what is typed as tags. */
  function take() {
    if (text.trim() === "") return;
    const typed = typedTags(text);
    text = "";
    tooLong = typed.tooLong;
    add(typed.tags);
  }

  function oninput(event: Event) {
    tooLong = false;
    if (event instanceof InputEvent && event.isComposing) return;
    if (endsTag(text)) take();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    const shortcut = (event.metaKey || event.ctrlKey) && !ON_TEXT.has(event.key.toLowerCase());
    if (event.key === "Enter" || event.key === "Escape" || shortcut) {
      take();
      if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
        event.preventDefault();
        onsave();
      }
    } else if (event.key === "Backspace" && text === "" && tags.length > 0) {
      event.preventDefault();
      onchange(tags.slice(0, -1));
    }
  }

  function remove(at: number) {
    onchange(tags.filter((_, i) => i !== at));
    input.focus();
  }

  function pick(tag: string) {
    text = "";
    tooLong = false;
    add([tag]);
    input.focus();
  }

  function onfocusout(event: FocusEvent) {
    if (event.currentTarget instanceof Element && event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget)) return;
    inside = false;
    take();
  }
</script>

<div class="tagging" role="group" aria-labelledby="{id}-label" data-tag-field onfocusin={() => (inside = true)} {onfocusout}>
  <label class="label" id="{id}-label" for="{id}-input">Tags</label>
  <div class="held">
    {#each tags as tag, i (i)}
      <button class="tag" data-tag={tag} aria-label="Remove tag {tag}" onclick={() => remove(i)}><span class="word" dir="auto">{tag}</span><Icon name="close" /></button>
    {/each}
    <input
      id="{id}-input"
      type="text"
      placeholder="Add a tag"
      autocomplete="off"
      autocapitalize="none"
      spellcheck="false"
      enterkeyhint="done"
      aria-describedby="{id}-note"
      bind:this={input}
      bind:value={text}
      {oninput}
      {onkeydown}
    />
  </div>
  {#if offered.length > 0}
    <!-- Pressed without taking the cursor out of the field. -->
    <div class="offered" role="group" aria-label="Tags in use">
      {#each offered as tag (tag)}
        <button class="offer" data-offered-tag={tag} onpointerdown={(e) => e.preventDefault()} onclick={() => pick(tag)}><Icon name="plus" /><span class="word" dir="auto">{tag}</span></button>
      {/each}
    </div>
  {/if}
  <p class="about" id="{id}-note" aria-live="polite">{tooLong ? `A tag is at most ${String(MAX_TAG)} characters.` : "One word each. A space or Enter adds it."}</p>
</div>

<style>
  .tagging {
    margin-top: 0.75rem;
  }

  .label {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .held,
  .offered {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.375rem;
    margin-top: 0.375rem;
  }

  .tag,
  .offer {
    display: inline-flex;
    align-items: center;
    gap: 0.375rem;
    min-width: 0;
    max-width: 100%;
    min-height: 2rem;
    padding: 0 0.625rem 0 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--select);
    box-shadow: inset 0 0 0 1px var(--rule);
    color: var(--ink);
    font: inherit;
    font-size: 0.8125rem;
    font-weight: 500;
    cursor: pointer;
  }

  .offer {
    padding: 0 0.75rem 0 0.5rem;
    background: none;
    box-shadow: inset 0 0 0 1px var(--line);
  }

  .offer:hover {
    background: var(--select);
  }

  /* A finger's height on a touch screen. */
  :global(.app:not(.wide)) .tag,
  :global(.app:not(.wide)) .offer {
    min-height: 2.75rem;
  }

  .tag :global(.icon),
  .offer :global(.icon) {
    flex: none;
    width: 0.875rem;
    height: 0.875rem;
    color: var(--muted);
  }

  .word {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  input {
    flex: 1 1 8rem;
    min-width: 0;
    min-height: 2.25rem;
    padding: 0 0.5rem;
    border: 0;
    border-radius: calc(var(--radius) - 2px);
    background: none;
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
  }

  input::placeholder {
    color: var(--muted);
  }

  .about {
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }
</style>
