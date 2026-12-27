<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One card, written as it's studied: its type and deck, Front above the
     red rule and Back below, Extra under More. A new card is added with
     Add (Cmd+Enter) and the fields clear for the next, keeping the type and
     tags; an
     open card saves as you go. -->
<script lang="ts">
  import { tick } from "svelte";
  import { isGone, type EditableCard } from "../core/api";
  import { useApp } from "../nav/context";
  import { clozeNumbers, nextClozeNumber } from "./cloze";
  import { blockAt, setBlockLanguage } from "./code-blocks";
  import ChooseCard from "./ChooseCard.svelte";
  import FormatQuestion from "./FormatQuestion.svelte";
  import { formatBlock } from "./formatters/block";
  import { clangDownload } from "./formatters/download";
  import { offeredTools, type Tools } from "./formatters/index";
  import { Question } from "./formatters/question.svelte";
  import { EMPTY, MAX_CHOICES, afterAdding, draftOf, inputOf, kindOf, overChoices, stillNeeds, studiedNumbers, type Draft } from "./draft";
  import type { FieldHandle } from "./field";
  import FieldEditor from "./FieldEditor.svelte";
  import type { FieldHooks } from "./hooks";
  import { ImagesInFlight, insertImages, keepImage } from "./images";
  import LanguageMenu from "./LanguageMenu.svelte";
  import PictureEditor from "./PictureEditor.svelte";
  import PictureTools from "./PictureTools.svelte";
  import { PictureDesk } from "./picture-desk.svelte";
  import { PictureEdit } from "./picture-edit.svelte";
  import { liftPicture } from "../card/picture";
  import AskDialog from "../names/AskDialog.svelte";
  import Preview from "./Preview.svelte";
  import SaveStatus from "./SaveStatus.svelte";
  import { LeaveGuard, type Stray } from "./leave.svelte";
  import { CardSaver, DECK_GONE } from "./saver.svelte";
  import Toolbar from "./Toolbar.svelte";
  import TagField from "./TagField.svelte";
  import { taking } from "./tags";
  import ToolRow from "./ToolRow.svelte";
  import Setting from "../settings/Setting.svelte";
  import Switch from "../settings/Switch.svelte";

  interface Props {
    /** The deck a new card goes in. */
    deck: string;
    /** The card to change, or `null` to write new ones. */
    card: EditableCard | null;
    /** The open card was added again after it was deleted elsewhere: nothing more typed here is saved. */
    onreadded?: () => void;
    /** Left without saving: nothing more typed here is saved. */
    onleft?: () => void;
  }

  const { deck: startDeck, card, onreadded, onleft }: Props = $props();
  const { library, editor, router } = useApp();
  const core = library.core;
  const IMAGE_TYPES = "image/png,image/jpeg,image/gif,image/webp,image/svg+xml";
  const PAST_LIMIT = "That would take this field past 256 KB, so it wasn't added.";

  // The props are where it starts: the editor owns the draft from then on.
  const first = (() => ({ card, deck: startDeck }))();
  const saver = first.card ? new CardSaver(core, first.card, () => void library.settle()) : null;
  const opened = first.card ? draftOf(first.card) : { ...EMPTY };
  let draft = $state<Draft>(opened);
  /** What is typed in Tags and not a tag yet. */
  let typedTag = $state("");
  let deck = $state(first.card?.deck ?? first.deck);
  /** Bumped to draw the fields again from the draft. */
  let drawn = $state(0);
  /** The field to put the cursor in when the fields are drawn again. */
  let focusOn = $state<"front" | "back" | "choices" | "extra" | null>(null);
  let previewing = $state(false);
  let adding = $state(false);
  let note = $state("");
  let more = $state(first.card ? first.card.extra !== "" || first.card.tags.length > 0 : false);
  let menu = $state.raw<{ anchor: HTMLElement; field: FieldHandle; from: number; info: string } | null>(null);
  let active: FieldHandle | null = null;
  // The field in use, for the phone's tool row; `moved` counts its cursor's moves.
  let place = $state.raw<FieldHandle["view"] | null>(null);
  let moved = $state(0);
  let root: HTMLDivElement;
  let fileInput: HTMLInputElement;

  /** The picture and boxes of a picture card, kept while the card is another type, to come back to. */
  let picture = $state.raw<PictureEdit | null>(opened.kind === "picture" ? pictureOf(opened.front, first.card?.studied) : null);
  let desk = $state.raw(new PictureDesk());
  let pictureEditor = $state<PictureEditor>();
  /** The picture's own field for choosing a file was asked for, not the image button of a text field. */
  let pickingPicture = false;
  /** A picture card has no Back of its own: only one brought from another type shows. */
  let backShown = $state(opened.back !== "");

  const labels = $derived(kindOf(draft.kind));
  const pictured = $derived(draft.kind === "picture" ? picture : null);
  const deckName = $derived(library.deck(deck)?.name ?? "");
  const stray = $derived(draft.kind !== "cloze" && clozeNumbers(pictured ? pictured.question : draft.front).length > 0);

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
    // A build that keeps no files (the web demo) leaves a dropped or pasted
    // image alone, as it offers no Image button.
    files: (view, files) => {
      if (!library.core.capabilities.files) {
        return false;
      }
      void addImages(view, files);
      return true;
    },
    format: (view, from) => void format(view, from),
    cursor: (view) => {
      place = view.hasFocus ? view : place === view ? null : place;
      moved += 1;
    },
  };

  /** The question's: an image put in it is the card's picture, while it has none. */
  const questionHooks: FieldHooks = {
    ...hooks,
    files: (view, files) => {
      const [file] = files;
      if (!file || !pickImage || !picture || picture.image) {
        return hooks.files?.(view, files) ?? false;
      }
      void usePicture(file);
      return true;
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
  const tools: Tools = offeredTools(
    {
      rustfmt: (code, width) => core.rustfmt(code, width),
    clang: () =>
      clangDownload.bytes({
        stored: () => core.clangFormat(),
        keep: (bytes) => core.keepClangFormat(bytes),
        ask: (text) => question.ask(text),
          fetch: (url) => fetch(url),
        }),
    },
    core.capabilities.formatters,
  );
  /** Picking an image file, where the build has files. */
  const pickImage = core.capabilities.files ? () => pickFor(false) : undefined;
  const pickPicture = core.capabilities.files ? () => pickFor(true) : undefined;

  function pickFor(card: boolean) {
    pickingPicture = card;
    fileInput.click();
  }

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

  /** The card as it reads now, with a tag still being typed. */
  function whole(): Draft {
    return { ...draft, tags: taking(draft.tags, typedTag).tags };
  }

  /** Hand the card as it reads now to the saver, when it is an open one. */
  function save() {
    saver?.change(whole(), deck);
  }

  function setTyped(text: string) {
    typedTag = text;
    save();
  }

  function set(part: "front" | "back" | "extra" | "choices", text: string) {
    draft = { ...draft, [part]: text };
    save();
  }

  function setNice(nice: boolean) {
    draft = { ...draft, nice };
    save();
  }

  function setTags(tags: readonly string[]) {
    draft = { ...draft, tags };
    save();
  }

  function pictureOf(front: string, studied: readonly string[] = []): PictureEdit {
    const onchange = () => {
      // Kept while the card is another type, whose front is what was typed.
      if (made === pictured) set("front", made.front);
    };
    const made: PictureEdit = new PictureEdit(front, studiedNumbers(studied), { fresh: saver === null, onchange });
    return made;
  }

  /** Another type for the card: asked first when that takes out boxes that have been studied. */
  let changing = $state<Draft["kind"] | null>(null);

  function chooseKind(kind: Draft["kind"]) {
    if (kind !== "picture" && pictured && pictured.lostWith(pictured.boxes.map((b) => b.id)).length > 0) {
      changing = kind;
    } else {
      setKind(kind);
    }
  }

  function setKind(kind: Draft["kind"]) {
    if (kind === "picture" && !pictured) {
      if (picture) {
        picture.retext(draft.front);
      } else {
        picture = pictureOf(liftPicture(draft.front), first.card?.studied);
      }
      backShown = draft.back !== "";
      draft = { ...draft, kind, front: picture.front };
    } else {
      // Its boxes mean nothing to another type, and would show as text.
      draft = { ...draft, kind, front: pictured && kind !== "picture" ? pictured.plain : draft.front };
    }
    save();
  }

  /** The fields are to be drawn again, as the draft has changed under them. */
  function redraw(studied?: readonly string[]) {
    picture = draft.kind === "picture" ? pictureOf(draft.front, studied) : null;
    desk = new PictureDesk();
    backShown = draft.back !== "";
    drawn += 1;
  }

  /** Pictures chosen, counted, and the one in use: one kept late never replaces one chosen after it. */
  let choices = 0;
  let inUse = 0;

  /** `file` as the card's picture; boxes already drawn stay where they are. */
  function usePicture(file: File): Promise<void> {
    const into = picture;
    const choice = ++choices;
    return inFlight.track(
      keepImage(core, file).then(async (kept) => {
        // Not under a box being drawn, whose press may yet come to nothing.
        await into?.rested();
        if (!kept.ok) {
          refuse(kept.why);
        } else if (choice < inUse) {
          return;
        } else if (into !== null && into === pictured) {
          inUse = choice;
          into.setImage(kept.src);
          note = "";
        } else {
          // Another type now, or the fields were replaced by the card as changed elsewhere.
          refuse("That picture wasn't used, as the card changed while Kata was keeping it.");
        }
      }),
    );
  }

  /** The button goes with the note: writing carries on in the field last written in. */
  async function makeCloze() {
    chooseKind("cloze");
    await tick();
    if (changing === null) {
      active?.focus();
    }
  }

  function setDeck(id: string) {
    deck = id;
    save();
  }

  /** Cmd+Enter: add a new card, or save an open one now. */
  async function commit() {
    if (saver) {
      await saver.flush();
    } else {
      await add();
    }
  }

  /** Once no image is being kept and no box is half drawn. */
  async function atRest() {
    do {
      await inFlight.settled();
      await pictured?.rested();
    } while (inFlight.busy);
  }

  async function add() {
    if (adding) {
      return;
    }
    // A tag still being typed goes in this card: a tap on Add needn't take the cursor out of Tags.
    const taken = taking(draft.tags, typedTag);
    draft = { ...draft, tags: taken.tags };
    typedTag = taken.left;
    // An image pasted just before Add goes in this card, not the next, and so does a box being drawn.
    adding = true;
    const before = refused;
    await atRest();
    adding = false;
    // One refused is said first.
    if (refused !== before) {
      return;
    }
    const needs = stillNeeds(draft);
    if (needs !== null) {
      note = needs;
      return;
    }
    adding = true;
    const sent = draft;
    const sentDrawn = pictured?.now;
    try {
      await core.addCards(deck, [inputOf(sent)]);
      // An image pasted while the card was written lands before the fields are drawn
      // again, so it starts the next card rather than going nowhere.
      await atRest();
      note = `Added to ${deckName}.`;
      draft = afterAdding(sent, draft, sentDrawn && pictured?.since(sentDrawn));
      // Closed again, unless Extra keeps what was typed after Add, or tags go on to the next card.
      more = draft.extra !== "" || draft.tags.length > 0 || typedTag !== "";
      // Carry on where the typing went; Front when nothing was typed. In Tags, not drawn again, the cursor is there still.
      const inTags = typedTag !== "" && document.activeElement?.closest("[data-tag-field]") != null;
      focusOn = (["front", "back", "choices", "extra"] as const).find((key) => draft[key] !== "") ?? (inTags ? null : "front");
      redraw();
      void library.reload().catch(() => undefined);
    } catch (error) {
      note = couldntAdd(error);
    } finally {
      adding = false;
    }
  }

  /** What a failed Add says; a deck deleted elsewhere leaves the list. */
  function couldntAdd(error: unknown): string {
    if (isGone(error)) {
      void library.settle();
      return DECK_GONE;
    }
    return "Kata couldn't add this card. Try again.";
  }

  /** An "add it as a new card" on its way: a second press waits for it. */
  let addingAgain = false;
  /** It is being written: nothing more can be typed, as it would be in no card. */
  let writingAgain = $state(false);

  async function addAgain() {
    if (guard.released || addingAgain) {
      return;
    }
    // Leaving stays held until the card is in: an add that fails keeps what was typed.
    addingAgain = true;
    try {
      // An image pasted just before goes in the new card, as with Add.
      const before = refused;
      await inFlight.settled();
      // Left without saving meanwhile: it isn't wanted. An image refused is said first.
      if (guard.released || refused !== before) {
        return;
      }
      const left = longTag.why();
      if (left !== null) {
        note = left;
        return;
      }
      writingAgain = true;
      await core.addCards(deck, [inputOf(whole())]);
      void library.reload().catch(() => undefined);
      if (guard.released) {
        return;
      }
      guard.release();
      note = "Added as a new card.";
      onreadded?.();
    } catch (error) {
      note = couldntAdd(error);
    } finally {
      addingAgain = false;
      writingAgain = false;
    }
  }

  function keepMine() {
    if (saver) {
      const theirs = saver.theirs;
      if (theirs?.kind === "picture") {
        picture?.learn(theirs.front, studiedNumbers(theirs.studied), saver.opened);
      }
      void saver.keepMine();
    }
  }

  function useTheirs() {
    if (saver) {
      const studied = saver.theirs?.studied;
      draft = saver.useTheirs();
      typedTag = "";
      deck = saver.deck;
      redraw(studied);
    }
  }

  const inFlight = new ImagesInFlight();
  /** Images and pastes that couldn't go in, each said in the note. */
  let refused = 0;

  function addImages(view: FieldHandle["view"], files: File[]): Promise<void> {
    return inFlight.track(insertImages(core, view, files, refuse));
  }

  /** Say why something couldn't go in. */
  function refuse(why: string) {
    refused += 1;
    note = why;
  }

  async function picked() {
    const files = [...(fileInput.files ?? [])];
    fileInput.value = "";
    if (pickingPicture) {
      if (files[0]) {
        await usePicture(files[0]);
      }
      return;
    }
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

  /** A tag too long to be one is in no save. */
  const longTag: Stray = {
    why: () => (taking([], typedTag).left === "" ? null : "A tag isn't saved: it's too long. Shorten it under More first."),
    leave: "Leave without that tag",
    drop: () => {
      setTags(whole().tags);
      typedTag = "";
    },
  };
  const guard = new LeaveGuard(saver, inFlight, longTag);

  function leaveAnyway() {
    guard.leaveAnyway();
    if (guard.released) {
      onleft?.();
    }
  }

  $effect(() => guard.attach(router));

  /**
   * Save what's waiting now. Resolves `true` once it's written; `false` if
   * it can't be yet, and the editor says why, with `retry` to leave anyway.
   */
  export function finish(retry: () => void): Promise<boolean> {
    return guard.finish(retry);
  }

  // Leaving saves what's waiting, and the pages beneath read it again.
  $effect(() => () => {
    question.answer(false);
    if (saver && !guard.released) {
      saver.dispose();
      void saver.flush().then(() => library.reload().catch(() => undefined));
    }
  });
</script>

<div class="editor" class:pictured data-editor bind:this={root}>
  <div class="choose">
    <ChooseCard kind={draft.kind} {deck} onkind={chooseKind} ondeck={setDeck} />
    <button class="preview-toggle" aria-pressed={previewing} onclick={togglePreview}>Preview</button>
    {#if !saver}
      <button class="add" disabled={adding} onclick={add}>Add card<kbd aria-hidden="true">Cmd+Enter</kbd></button>
    {/if}
  </div>

  {#if saver && !guard.released}
    <SaveStatus {saver} onkeep={keepMine} onuse={useTheirs} onaddagain={() => void addAgain()} />
  {/if}
  {#if guard.held}
    <p class="held" role="alert" data-leave-held>
      {guard.held}
      <button class="link" onclick={leaveAnyway}>{guard.leaveWords}</button>
    </p>
  {/if}

  <!-- Preview hides the fields rather than closing them, so their Undo stays. -->
  {#if previewing}
    <div class="card"><Preview card={inputOf(draft)} /></div>
  {/if}
  <div class="writing" hidden={previewing} inert={writingAgain}>
    {#if pictured}
      <PictureTools edit={pictured} {desk} onundo={() => pictureEditor?.undo()} onpick={pickPicture} away={place !== null || desk.typing} />
    {:else}
      <div class="top-tools">
        <Toolbar target={() => active} onimage={pickImage} onlanguage={languageFromToolbar} onformat={formatFromToolbar} />
      </div>
    {/if}
    <div class="card" data-kind={draft.kind}>
      <!-- Redrawn only when the text is replaced whole (a card added, theirs kept), not by a type change. -->
      {#key drawn}
        {#if pictured}
          <PictureEditor
            bind:this={pictureEditor}
            edit={pictured}
            {desk}
            live={!editor.source}
            hooks={questionHooks}
            startFocused={focusOn === "front"}
            onfocus={(f) => (active = f)}
            onrefused={() => refuse(PAST_LIMIT)}
            onpick={pickPicture}
            onfile={(file) => void usePicture(file)}
            onsave={() => void commit()}
          />
        {:else}
          <FieldEditor
            name="front"
            label={labels.front}
            value={draft.front}
            live={!editor.source}
            {hooks}
            startFocused={focusOn === "front"}
            onchange={(t) => set("front", t)}
            onfocus={(f) => (active = f)}
            onrefused={() => refuse(PAST_LIMIT)}
          />
        {/if}
        {#if !pictured || backShown}
          <div class="rule" class:red={draft.kind !== "cloze"}></div>
          <FieldEditor
            name="back"
            startFocused={focusOn === "back"}
            label={labels.back}
            aside={draft.kind === "cloze" || pictured ? "optional" : undefined}
            value={draft.back}
            live={!editor.source}
            {hooks}
            onchange={(t) => set("back", t)}
            onfocus={(f) => (active = f)}
            onrefused={() => refuse(PAST_LIMIT)}
          />
        {/if}
        {#if draft.kind === "multiple_choice"}
          <div class="rule"></div>
          <FieldEditor
            name="choices"
            startFocused={focusOn === "choices"}
            label="Wrong options"
            aside="one per line, up to {MAX_CHOICES}"
            value={draft.choices}
            live={false}
            {hooks}
            onchange={(t) => set("choices", t)}
            onfocus={(f) => (active = f)}
            onrefused={() => refuse(PAST_LIMIT)}
          />
        {/if}
      {/key}
      <details class="more" bind:open={more}>
        <summary>More</summary>
        {#key drawn}
          <FieldEditor
            name="extra"
            startFocused={focusOn === "extra"}
            label="Extra"
            aside="shown with the answer"
            value={draft.extra}
            live={!editor.source}
            {hooks}
            onchange={(t) => set("extra", t)}
            onfocus={(f) => (active = f)}
            onrefused={() => refuse(PAST_LIMIT)}
          />
        {/key}
        <!-- Not redrawn: a tag typed as a card is added carries on, for the next. -->
        <TagField tags={draft.tags} {deck} onchange={setTags} typed={typedTag} ontype={setTyped} onsave={() => void commit()} />
        {#if saver}
          <div class="nice">
            <Setting name="Nice to learn" note="This card can wait when your day is full.">
              {#snippet children(named)}<Switch {...named} on={draft.nice} onswitch={setNice} />{/snippet}
            </Setting>
          </div>
        {/if}
      </details>
      {#if labels.note}<p class="kind-note">{labels.note}</p>{/if}
    </div>
  </div>

  {#if changing}
    {@const kind = changing}
    <AskDialog
      title="Change this card's type?"
      body="You've studied questions on its picture. Its boxes are taken out, so they won't be asked any more."
      answers={[{ label: "Change type", kind: "danger", act: () => Promise.resolve(setKind(kind)) }]}
      onclose={() => (changing = null)}
    />
  {/if}
  <FormatQuestion {question} />
  <p class="note" data-editor-note aria-live="polite">{note}</p>
  {#if draft.kind === "multiple_choice" && overChoices(draft.choices)}
    <p class="note" data-choices-over>A card keeps {MAX_CHOICES} wrong options: the ones after the {MAX_CHOICES}th aren't kept.</p>
  {/if}
  {#if stray}
    <p class="note" data-stray-clozes>Clozes only work on Cloze cards. <button class="link" onclick={() => void makeCloze()}>Make this a Cloze card</button></p>
  {/if}
  <ToolRow
    view={previewing ? null : (place ?? menu?.field.view ?? null)}
    {moved}
    onimage={pickImage}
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

  /* Room for the picture with its questions beside it. */
  .pictured {
    max-width: 68rem;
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

  .nice {
    margin-top: 0.75rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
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
