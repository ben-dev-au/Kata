<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Formatting for the field last in use. One tab stop: arrow keys move
     along it. Pressing a button keeps the cursor where it was. -->
<script lang="ts">
  import type { EditorView } from "@codemirror/view";
  import { commands } from "./commands";
  import type { FieldHandle } from "./field";

  interface Props {
    /** The field the buttons act on, or none yet. */
    target: () => FieldHandle | null;
    /** Left out where the build has no files: the Image button goes too. */
    onimage?: (() => void) | undefined;
    /** Choose the language of the code block at the cursor. */
    onlanguage: (button: HTMLButtonElement) => void;
    /** Format the code block at the cursor. */
    onformat: () => void;
  }

  const { target, onimage, onlanguage, onformat }: Props = $props();

  interface Tool {
    key: string;
    label: string;
    keys: string;
    text: string;
    /** What a formatting button does; the image, language and format buttons ask the owner. */
    run?: (view: EditorView) => void;
  }

  const TOOLS: readonly Tool[] = [
    { key: "bold", label: "Bold", keys: "Cmd+B", text: "B", run: (v) => commands.bold(v) },
    { key: "italic", label: "Italic", keys: "Cmd+I", text: "I", run: (v) => commands.italic(v) },
    { key: "code", label: "Inline code", keys: "Cmd+E", text: "`x`", run: (v) => commands.code(v) },
    { key: "block", label: "Code block", keys: "Cmd+Shift+K", text: "{ }", run: (v) => commands.codeBlock(v) },
    { key: "language", label: "Code language", keys: "", text: "Lang" },
    { key: "format", label: "Format code", keys: "Shift+Alt+F", text: "Format" },
    { key: "list", label: "List", keys: "", text: "List", run: (v) => commands.list(v) },
    { key: "cloze", label: "Cloze", keys: "Cmd+Shift+C", text: "[...]", run: (v) => commands.cloze(v, false) },
    { key: "maths", label: "Maths", keys: "Cmd+Shift+M", text: "∑", run: (v) => commands.maths(v) },
    { key: "image", label: "Image", keys: "", text: "Image" },
  ];

  const shown = $derived(onimage ? TOOLS : TOOLS.filter((tool) => tool.key !== "image"));

  let current = $state(0);
  let bar: HTMLDivElement;

  function use(tool: Tool, button: HTMLButtonElement) {
    if (tool.key === "image") {
      onimage?.();
      return;
    }
    if (tool.key === "language") {
      onlanguage(button);
      return;
    }
    if (tool.key === "format") {
      onformat();
      return;
    }
    const field = target();
    if (field && tool.run) {
      tool.run(field.view);
      field.focus();
    }
  }

  function onkeydown(event: KeyboardEvent) {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    if (step === 0 && event.key !== "Home" && event.key !== "End") {
      return;
    }
    event.preventDefault();
    const last = shown.length - 1;
    current = event.key === "Home" ? 0 : event.key === "End" ? last : (current + step + shown.length) % shown.length;
    bar.querySelectorAll<HTMLButtonElement>("button")[current]?.focus();
  }
</script>

<div class="toolbar" role="toolbar" aria-label="Formatting" tabindex="-1" bind:this={bar} {onkeydown}>
  {#each shown as tool, i (tool.key)}
    <button
      class={tool.key}
      data-tool={tool.key}
      aria-label={tool.label}
      title={tool.keys ? `${tool.label} (${tool.keys})` : tool.label}
      tabindex={i === current ? 0 : -1}
      onfocus={() => (current = i)}
      onmousedown={(event) => event.preventDefault()}
      onclick={(event) => use(tool, event.currentTarget)}>{tool.text}</button
    >
  {/each}
</div>

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 0.125rem;
    width: fit-content;
    max-width: 100%;
    padding: 0.25rem;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  button {
    min-width: 2.25rem;
    min-height: 2.25rem;
    padding: 0 0.625rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--ink);
    font-size: 0.875rem;
    cursor: pointer;
  }

  button:hover {
    background: var(--select);
  }

  .bold {
    font-weight: 700;
  }

  .italic {
    font-style: italic;
    font-family: Georgia, serif;
  }

  .code,
  .block,
  .cloze {
    font-family: var(--font-mono);
    font-size: 0.8125rem;
  }
</style>
