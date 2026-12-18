<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The phone's tool row, riding on the keyboard while a field is in use.
     In prose: bold, italic, code, cloze, image and Next. In code: the
     block's language, outdent, indent, cloze, Format and the symbols a
     phone keyboard hides. Wide screens use the toolbar instead. -->
<script lang="ts">
  import type { EditorView } from "@codemirror/view";
  import { onMount } from "svelte";
  import { blockAt, chosenLanguage, indent, languageFor, outdent } from "./code-blocks";
  import { commands } from "./commands";
  import { keyboardInset } from "./phone-input";

  interface Props {
    /** The field in use, or none (the row hides). */
    view: EditorView | null;
    /** Counts the field's moves, so the row follows the cursor. */
    moved: number;
    onimage?: (() => void) | undefined;
    /** Choose the block's language; without it, the language only shows. */
    onlanguage?: (button: HTMLButtonElement) => void;
    /** Format the block; without it, there is no Format button. */
    onformat?: () => void;
    /** Next: the next field, or the next row down. */
    onnext: () => void;
    /** A table's row: Enter shows as Next, so New line is a button. */
    table?: boolean;
  }

  const { view, moved, onimage, onlanguage, onformat, onnext, table = false }: Props = $props();
  const SYMBOLS = ["{", "}", "[", "]", "<", ">", ";", ":", "=", "_", "|", "\\", "`", "~"];

  const block = $derived.by(() => {
    void moved;
    return view ? blockAt(view.state) : null;
  });
  const code = $derived(block?.inCode ? block : null);
  const language = $derived(code ? (languageFor(code.info)?.name ?? (chosenLanguage(code.info) || "Plain text")) : "");
  let inset = $state(0);
  let height = $state(0);

  onMount(() => {
    const viewport = window.visualViewport;
    if (!viewport) {
      return;
    }
    const follow = () => {
      // Above the keyboard, or above the tabs when there is none on screen (a hardware keyboard).
      const tabs = document.querySelector<HTMLElement>("[data-tabs]");
      const below = tabs ? window.innerHeight - tabs.getBoundingClientRect().top : 0;
      inset = Math.max(keyboardInset(window.innerHeight, viewport), below);
    };
    follow();
    viewport.addEventListener("resize", follow);
    viewport.addEventListener("scroll", follow);
    return () => {
      viewport.removeEventListener("resize", follow);
      viewport.removeEventListener("scroll", follow);
    };
  });

  /** Run `change` on the field and keep the keyboard up. */
  function act(change: (view: EditorView) => unknown) {
    if (view) {
      change(view);
      view.focus();
    }
  }

  function insert(text: string) {
    act((v) => v.dispatch(v.state.replaceSelection(text)));
  }
</script>

{#if view}
  <!-- Room at the page's end, so the last lines can scroll up above the keyboard and the row. -->
  <div class="room" style:height="{inset + height}px" aria-hidden="true"></div>
  <div class="row" bind:offsetHeight={height} role="toolbar" aria-label="Formatting" style:bottom="{inset}px" data-tool-row={code ? "code" : "prose"}>
    <!-- Buttons keep the field's focus, so the keyboard stays up. -->
    {#if code}
      {#if onlanguage}
        <button class="language" data-tool="language" aria-label="Code language: {language}. Change" onmousedown={(e) => e.preventDefault()} onclick={(e) => onlanguage(e.currentTarget)}
          >{language}</button
        >
      {:else}
        <span class="language">{language}</span>
      {/if}
      <button aria-label="Outdent" onmousedown={(e) => e.preventDefault()} onclick={() => act(outdent)}>⇤</button>
      <button aria-label="Indent" onmousedown={(e) => e.preventDefault()} onclick={() => act(indent)}>⇥</button>
      <button class="mono" aria-label="Cloze" onmousedown={(e) => e.preventDefault()} onclick={() => act((v) => commands.cloze(v, false))}>[...]</button>
      {#if onformat}
        <button class="format" data-tool="format" aria-label="Format code" onmousedown={(e) => e.preventDefault()} onclick={onformat}>Format</button>
      {/if}
      <span class="sep" aria-hidden="true"></span>
      {#each SYMBOLS as symbol (symbol)}
        <button class="mono" aria-label="Insert {symbol}" onmousedown={(e) => e.preventDefault()} onclick={() => insert(symbol)}>{symbol}</button>
      {/each}
    {:else}
      {#if table}
        <button aria-label="New line" onmousedown={(e) => e.preventDefault()} onclick={() => insert("\n")}>↵</button>
      {/if}
      <button class="bold" aria-label="Bold" onmousedown={(e) => e.preventDefault()} onclick={() => act(commands.bold)}>B</button>
      <button class="italic" aria-label="Italic" onmousedown={(e) => e.preventDefault()} onclick={() => act(commands.italic)}>I</button>
      <button class="mono" aria-label="Inline code" onmousedown={(e) => e.preventDefault()} onclick={() => act(commands.code)}>`x`</button>
      <button class="mono" aria-label="Code block" onmousedown={(e) => e.preventDefault()} onclick={() => act(commands.codeBlock)}>{"{ }"}</button>
      <button class="mono" aria-label="Cloze" onmousedown={(e) => e.preventDefault()} onclick={() => act((v) => commands.cloze(v, false))}>[...]</button>
      {#if onimage}
        <button aria-label="Image" onmousedown={(e) => e.preventDefault()} onclick={onimage}>Image</button>
      {/if}
    {/if}
    <button class="next" aria-label="Next" onmousedown={(e) => e.preventDefault()} onclick={onnext}>Next</button>
  </div>
{/if}

<style>
  .row {
    position: fixed;
    inset-inline: 0;
    z-index: 20;
    display: flex;
    align-items: center;
    gap: 0.125rem;
    padding: 0.25rem 0.375rem;
    overflow-x: auto;
    scrollbar-width: none;
    background: var(--surface);
    box-shadow: 0 -1px 0 var(--line);
  }

  :global(.app.wide) .row,
  :global(.app.wide) .room {
    display: none;
  }

  button {
    flex: none;
    min-width: 2.5rem;
    min-height: 2.625rem;
    padding: 0 0.5rem;
    border: 0;
    border-radius: 0.625rem;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
  }

  button:active {
    background: var(--select);
  }

  .bold {
    font-weight: 700;
  }

  .italic {
    font-style: italic;
    font-family: Georgia, serif;
  }

  .mono {
    font-family: var(--font-mono);
  }

  .language,
  .format,
  .next {
    display: inline-flex;
    align-items: center;
    min-height: 2.125rem;
    border-radius: 999px;
    font-size: 0.84375rem;
    font-weight: 600;
  }

  .language {
    padding: 0 0.75rem;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
  }

  .format {
    background: var(--action);
    color: var(--action-ink);
  }

  .next {
    margin-inline-start: auto;
    background: var(--sunk);
  }

  .sep {
    flex: none;
    width: 1px;
    height: 1.375rem;
    margin: 0 0.1875rem;
    background: var(--line);
  }
</style>
