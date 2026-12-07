<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One card, written as it's studied: its type and deck, Front above the
     red rule and Back below, Extra under More. A new card is added with
     Add (Cmd+Enter) and the fields clear for the next, keeping the type; an
     open card saves as you go. -->
<script lang="ts">
  import { tick } from "svelte";
  import type { EditableCard } from "../core/api";
  import { useApp } from "../nav/context";
  import { clozeNumbers, nextClozeNumber } from "./cloze";
  import { blockAt, setBlockLanguage } from "./code-blocks";
  import ChooseCard from "./ChooseCard.svelte";
  import { commands } from "./commands";
  import FormatQuestion from "./FormatQuestion.svelte";
  import { formatBlock } from "./formatters/block";
  import { clangDownload } from "./formatters/download";
  import type { Tools } from "./formatters/index";
  import { Question } from "./formatters/question.svelte";
  import { EMPTY, MAX_CHOICES, afterAdding, draftOf, inputOf, kindOf, overChoices, readyToAdd, type Draft } from "./draft";
  import type { FieldHandle } from "./field";
  import FieldEditor from "./FieldEditor.svelte";
  import type { FieldHooks } from "./hooks";
  import { keepImage } from "./images";
  import LanguageMenu from "./LanguageMenu.svelte";
  import Preview from "./Preview.svelte";
  import SaveStatus from "./SaveStatus.svelte";
  import { CardSaver } from "./saver.svelte";
  import Toolbar from "./Toolbar.svelte";
  import ToolRow from "./ToolRow.svelte";

  interface Props {
    /** The deck a new card goes in. */
    deck: string;
    /** The card to change, or `null` to write new ones. */
    card: EditableCard | null;
    /** The open card was added again after it was deleted elsewhere. */
    onreadded?: () => void;
  }

  const { deck: startDeck, card, onreadded }: Props = $props();
  const { library, editor, router } = useApp();
  const core = library.core;
  const IMAGE_TYPES = "image/png,image/jpeg,image/gif,image/webp";
  const PAST_LIMIT = "That would take this field past 256 KB, so it wasn't added.";

  // The props are where it starts: the editor owns the draft from then on.
  const first = (() => ({ card, deck: startDeck }))();
  const saver = first.card ? new CardSaver(core, first.card) : null;
  let draft = $state<Draft>(first.card ? draftOf(first.card) : { ...EMPTY });
  let deck = $state(first.card?.deck ?? first.deck);
  /** Bumped to draw the fields again from the draft. */
  let drawn = $state(0);
  let focusFront = $state(false);
  let previewing = $state(false);
  let adding = $state(false);
  let note = $state("");
  let more = $state(first.card ? first.card.extra !== "" : false);
  let menu = $state.raw<{ anchor: HTMLElement; field: FieldHandle; from: number; info: string } | null>(null);
  let active: FieldHandle | null = null;
  // The field in use, for the phone's tool row; `moved` counts its cursor's moves.
  let place = $state.raw<FieldHandle["view"] | null>(null);
  let moved = $state(0);
  let root: HTMLDivElement;
  let fileInput: HTMLInputElement;

  const labels = $derived(kindOf(draft.kind));
  const deckName = $derived(library.deck(deck)?.name ?? "");
  const stray = $derived(draft.kind !== "cloze" && clozeNumbers(draft.front).length > 0);

  const hooks: FieldHooks = {
    save: () => {
      void commit();
      return true;
    },
    nextCloze: (same) => nextClozeNumber(draft.front, same),
    defaultLanguage: () => library.deck(deck)?.codeLanguage ?? "",
    languageMenu: (view, from, anchor) => {
      if (active?.view === view) {
        openMenu(active, from, anchor);
      }
    },
    files: (view, files) => {
      void addImages(view, files);
      return true;
    },
    format: (view, from) => void format(view, from),
    cursor: (view) => {
      place = view.hasFocus ? view : place === view ? null : place;
      moved += 1;
    },
  };

  /** Next on the phone's tool row: the next field down, opening More if it's there. */
  async function nextField() {
    const fields = [...root.querySelectorAll<HTMLElement>(".cm-content")];
    const at = fields.findIndex((content) => content.contains(document.activeElement));
    const next = fields[at + 1];
    if (next?.closest("details:not([open])")) {
      more = true;
      await tick();
    }
    next?.focus();
  }

  const question = new Question();
  const tools: Tools = {
    rustfmt: (code, width) => core.rustfmt(code, width),
    clang: () =>
      clangDownload.bytes({
        stored: () => core.clangFormat(),
        keep: (bytes) => core.keepClangFormat(bytes),
        ask: (text) => question.ask(text),
        fetch: (url) => fetch(url),
      }),
  };

  async function format(view: FieldHandle["view"], from: number) {
    note = await formatBlock(view, from, editor.width, tools);
  }

  function formatFromToolbar() {
    const block = active ? blockAt(active.view.state) : null;
    if (!active || !block) {
      note = "Put the cursor in a code block first.";
      return;
    }
    const field = active;
    void format(field.view, block.from).then(() => field.focus());
  }

  function set(part: "front" | "back" | "extra" | "choices", text: string) {
    draft = { ...draft, [part]: text };
    saver?.change(draft, deck);
  }

  function setKind(kind: Draft["kind"]) {
    draft = { ...draft, kind };
    saver?.change(draft, deck);
  }

  function setDeck(id: string) {
    deck = id;
    saver?.change(draft, deck);
  }

  /** Cmd+Enter: add a new card, or save an open one now. */
  async function commit() {
    if (saver) {
      await saver.flush();
    } else {
      await add();
    }
  }

  async function add() {
    if (adding) {
      return;
    }
    if (!readyToAdd(draft)) {
      note = draft.front.trim() === "" ? `Write the ${labels.front.toLowerCase()} first.` : "Add a cloze first: select words, then press Cloze.";
      return;
    }
    adding = true;
    const sent = draft;
    try {
      await core.addCards(deck, [inputOf(sent)]);
      note = `Added to ${deckName}.`;
      draft = afterAdding(sent, draft);
      more = false;
      focusFront = true;
      drawn += 1;
      void library.reload().catch(() => undefined);
    } catch {
      note = "Kata couldn't add this card. Try again.";
    } finally {
      adding = false;
    }
  }

  async function addAgain() {
    if (released) {
      return;
    }
    // Stop asking now, so a second press can't add it twice.
    released = true;
    try {
      await core.addCards(deck, [inputOf(draft)]);
      saver?.dispose();
      held = null;
      note = "Added as a new card.";
      void library.reload().catch(() => undefined);
      onreadded?.();
    } catch {
      released = false;
      note = "Kata couldn't add this card. Try again.";
    }
  }

  function useTheirs() {
    if (saver) {
      draft = saver.useTheirs();
      deck = saver.deck;
      drawn += 1;
    }
  }

  async function addImages(view: FieldHandle["view"], files: File[]) {
    for (const file of files) {
      const kept = await keepImage(core, file);
      if (kept.ok) {
        commands.insert(view, kept.markdown);
      } else {
        note = kept.why;
      }
    }
  }

  async function picked() {
    const files = [...(fileInput.files ?? [])];
    fileInput.value = "";
    const field = active;
    if (field && files.length > 0) {
      await addImages(field.view, files);
      field.focus();
    }
  }

  function openMenu(field: FieldHandle, from: number, anchor: HTMLElement) {
    menu = { anchor, field, from, info: blockAt(field.view.state, from + 1)?.info ?? "" };
  }

  function languageFromToolbar(button: HTMLButtonElement) {
    const block = active ? blockAt(active.view.state) : null;
    if (!active || !block) {
      note = "Put the cursor in a code block first.";
      return;
    }
    openMenu(active, block.from, button);
  }

  function closeMenu(choice?: string) {
    if (!menu) {
      return;
    }
    if (choice !== undefined) {
      setBlockLanguage(menu.field.view, menu.from, choice);
    }
    menu.field.focus();
    menu = null;
  }

  async function togglePreview() {
    previewing = !previewing;
    await tick();
  }

  /** Leaving was refused for work not saved; `retry` leaves anyway. */
  let held = $state<{ retry: () => void } | null>(null);
  /** Left without saving, or added again as a new card: this card is written no more. */
  let released = $state(false);

  /** Whether leaving now would lose what was typed: a choice not yet made, or a save that failed. */
  function unsaved(): boolean {
    const state = saver?.state;
    return !released && (state === "changedElsewhere" || state === "failed" || state === "gone");
  }

  // A phone may close an app once it's in the background: save at once rather than after the pause.
  $effect(() => {
    const hidden = () => {
      if (document.visibilityState === "hidden" && saver && !released) {
        void saver.flush();
      }
    };
    document.addEventListener("visibilitychange", hidden);
    return () => document.removeEventListener("visibilitychange", hidden);
  });

  // Leaving the page asks first while work isn't saved.
  $effect(() =>
    router.hold((retry) => {
      if (!unsaved()) {
        return true;
      }
      held = { retry };
      return false;
    }),
  );

  /**
   * Save what's waiting now. Resolves `true` once it's written; `false` if
   * it can't be yet, and the editor says why, with `retry` to leave anyway.
   */
  export async function finish(retry: () => void): Promise<boolean> {
    if (saver) {
      await saver.flush();
    }
    if (unsaved()) {
      held = { retry };
      return false;
    }
    return true;
  }

  function leaveAnyway() {
    const retry = held?.retry;
    held = null;
    released = true;
    saver?.dispose();
    retry?.();
  }

  // Once it's resolved, the question goes.
  $effect(() => {
    if (held && !unsaved()) {
      held = null;
    }
  });

  // Leaving saves what's waiting, and the pages beneath read it again.
  $effect(() => () => {
    question.answer(false);
    if (saver && !released) {
      saver.dispose();
      void saver.flush().then(() => library.reload().catch(() => undefined));
    }
  });
</script>

<div class="editor" data-editor bind:this={root}>
  <div class="choose">
    <ChooseCard kind={draft.kind} {deck} onkind={setKind} ondeck={setDeck} />
    <button class="preview-toggle" aria-pressed={previewing} onclick={togglePreview}>Preview</button>
    {#if !saver}
      <button class="add" disabled={adding} onclick={add}>Add card<kbd aria-hidden="true">Cmd+Enter</kbd></button>
    {/if}
  </div>

  {#if saver && !released}
    <SaveStatus {saver} onkeep={() => void saver.keepMine()} onuse={useTheirs} onaddagain={() => void addAgain()} />
  {/if}
  {#if held}
    <p class="held" role="alert" data-leave-held>
      This edit isn't saved: choose above first.
      <button class="link" onclick={leaveAnyway}>Leave without saving</button>
    </p>
  {/if}

  <!-- Preview hides the fields rather than closing them, so their Undo stays. -->
  {#if previewing}
    <div class="card"><Preview card={inputOf(draft)} /></div>
  {/if}
  <div class="writing" hidden={previewing}>
    <div class="top-tools">
      <Toolbar target={() => active} onimage={() => fileInput.click()} onlanguage={languageFromToolbar} onformat={formatFromToolbar} />
    </div>
    <div class="card" data-kind={draft.kind}>
      <!-- Redrawn only when the text is replaced whole (a card added, theirs kept), not by a type change. -->
      {#key drawn}
        <FieldEditor
          name="front"
          label={labels.front}
          value={draft.front}
          live={!editor.source}
          {hooks}
          startFocused={focusFront}
          onchange={(t) => set("front", t)}
          onfocus={(f) => (active = f)}
          onrefused={() => (note = PAST_LIMIT)}
        />
        <div class="rule" class:red={draft.kind !== "cloze"}></div>
        <FieldEditor
          name="back"
          label={labels.back}
          aside={draft.kind === "cloze" ? "optional" : undefined}
          value={draft.back}
          live={!editor.source}
          {hooks}
          onchange={(t) => set("back", t)}
          onfocus={(f) => (active = f)}
          onrefused={() => (note = PAST_LIMIT)}
        />
        {#if draft.kind === "multiple_choice"}
          <div class="rule"></div>
          <FieldEditor
            name="choices"
            label="Wrong options"
            aside="one per line, up to {MAX_CHOICES}"
            value={draft.choices}
            live={false}
            {hooks}
            onchange={(t) => set("choices", t)}
            onfocus={(f) => (active = f)}
            onrefused={() => (note = PAST_LIMIT)}
          />
        {/if}
        <details class="more" bind:open={more}>
          <summary>More</summary>
          <FieldEditor
            name="extra"
            label="Extra"
            aside="shown with the answer"
            value={draft.extra}
            live={!editor.source}
            {hooks}
            onchange={(t) => set("extra", t)}
            onfocus={(f) => (active = f)}
            onrefused={() => (note = PAST_LIMIT)}
          />
        </details>
      {/key}
      {#if labels.note}<p class="kind-note">{labels.note}</p>{/if}
    </div>
  </div>

  <FormatQuestion {question} />
  <p class="note" data-editor-note aria-live="polite">{note}</p>
  {#if draft.kind === "multiple_choice" && overChoices(draft.choices)}
    <p class="note" data-choices-over>A card keeps {MAX_CHOICES} wrong options: the ones after the {MAX_CHOICES}th aren't kept.</p>
  {/if}
  {#if stray}
    <p class="note" data-stray-clozes>Clozes only work on Cloze cards. <button class="link" onclick={() => setKind("cloze")}>Make this a Cloze card</button></p>
  {/if}
  <ToolRow
    view={previewing ? null : (place ?? menu?.field.view ?? null)}
    {moved}
    onimage={() => fileInput.click()}
    onlanguage={languageFromToolbar}
    onformat={formatFromToolbar}
    onnext={nextField}
  />
  <input class="files" type="file" accept={IMAGE_TYPES} multiple tabindex="-1" aria-hidden="true" bind:this={fileInput} onchange={picked} />
  {#if menu}
    <LanguageMenu anchor={menu.anchor} info={menu.info} onchoose={(id) => closeMenu(id)} onclose={() => closeMenu()} />
  {/if}
</div>

<style>
  .editor {
    display: grid;
    gap: 0.75rem;
    max-width: 44rem;
  }

  .choose {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 0.5rem 0.75rem;
  }

  .preview-toggle,
  .add {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font-weight: 600;
    cursor: pointer;
  }

  .preview-toggle[aria-pressed="true"],
  .add {
    background: var(--action);
    color: var(--action-ink);
    box-shadow: none;
  }

  .add {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    margin-inline-start: auto;
  }

  kbd {
    font: inherit;
    font-size: 0.75rem;
    font-weight: 500;
    opacity: 0.7;
  }

  /* On a phone the tool row above the keyboard takes the toolbar's place. */
  :global(.app:not(.wide)) .top-tools {
    display: none;
  }

  :global(.app:not(.wide)) kbd {
    display: none;
  }

  /* Part of the editor's own layout; hidden while previewing. */
  .writing:not([hidden]) {
    display: contents;
  }

  .card {
    padding: 0.875rem 1.125rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .rule {
    height: 1px;
    margin: 0.75rem 0;
    background: var(--ruled);
  }

  .rule.red {
    height: 1.5px;
    background: var(--danger);
  }

  .more {
    margin-top: 0.75rem;
  }

  .more summary {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }

  .more[open] summary {
    margin-bottom: 0.5rem;
  }

  .kind-note,
  .held {
    margin: 0;
    padding: 0.5rem 0.75rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: inset 3px 0 0 var(--danger);
    font-size: 0.875rem;
  }

  .note {
    margin: 0;
    color: var(--muted);
    font-size: 0.875rem;
  }

  .kind-note {
    margin-top: 0.75rem;
    font-size: 0.8125rem;
  }

  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }

  .files {
    display: none;
  }
</style>
