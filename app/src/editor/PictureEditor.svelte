<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A picture card being written: its question, its picture with the boxes
     drawn over it, and beside it (under it, on a phone) every question
     those make, with a name for each. Whatever a drag does has a way by
     the keyboard too: a box is put in the middle, moved with the arrow
     keys, sized with Shift and taken out with Delete. -->
<script lang="ts">
  import { tick } from "svelte";
  import { useApp } from "../nav/context";
  import BoxShape from "../card/BoxShape.svelte";
  import { imageAddress } from "../card/media";
  import PictureFrame from "../card/PictureFrame.svelte";
  import { zoomGestures } from "../card/zoom-gestures";
  import AskDialog from "../names/AskDialog.svelte";
  import Icon from "../nav/Icon.svelte";
  import Choices from "../settings/Choices.svelte";
  import { boxGestures } from "./box-gestures";
  import type { FieldHandle } from "./field";
  import FieldEditor from "./FieldEditor.svelte";
  import type { FieldHooks } from "./hooks";
  import PictureQuestions from "./PictureQuestions.svelte";
  import type { PictureDesk } from "./picture-desk.svelte";
  import { middleOf, movedBy, sizedBy } from "./picture-draw";
  import type { EditBox, PictureEdit } from "./picture-edit.svelte";

  interface Props {
    edit: PictureEdit;
    desk: PictureDesk;
    /** The question's, as any field's. */
    live: boolean;
    hooks: FieldHooks;
    startFocused: boolean;
    onfocus: (field: FieldHandle) => void;
    onrefused: () => void;
    /** Choose the picture from the device's files; left out where the build keeps none. */
    onpick?: (() => void) | undefined;
    /** A picture was pasted or dropped. */
    onfile: (file: File) => void;
    onsave: () => void;
  }

  const { edit, desk, live, hooks, startFocused, onfocus, onrefused, onpick, onfile, onsave }: Props = $props();
  const { motion } = useApp();
  const STEP = 0.01;
  let root: HTMLElement;
  let shape = 1;
  let dropping = $state(false);
  /** The question waiting for another to be joined to it. */
  let joining = $state<number | null>(null);
  /** Something studied would go: asked first. */
  let asking = $state.raw<{ title: string; body: string; label: string; act: () => void } | null>(null);
  const id = $props.id();
  /** Whether there is anything to list beside the picture. */
  const listed = $derived(edit.image !== null || edit.boxes.length > 0 || edit.broken.length > 0);
  const src = $derived(edit.image ? (imageAddress(edit.image.src) ?? null) : null);

  const zooming = zoomGestures({ view: () => desk.view, look: (view) => desk.look(view), one: () => false, room: () => desk.room });
  // Made once: they read what they need as they are used.
  const drawing = (() =>
    boxGestures({
      edit,
      desk,
      shape: () => shape,
      onpress: (box) => {
        // Chosen to be joined by its click, which the keyboard and a screen reader send too.
        if (joining !== null && box !== null) return false;
        joining = null;
        edit.selected = box;
        return true;
      },
      ondone: (box) => void focusBox(box),
    }))();

  async function focusBox(box: number) {
    await tick();
    root.querySelector<HTMLElement>(`[data-box="${String(box)}"]`)?.focus({ preventScroll: true });
  }

  function says({ box }: EditBox): string {
    if (box.numbers.length === 0) {
      return box.form === "text" ? `Label: ${box.name}` : "A cover, not asked";
    }
    return `Question ${box.numbers.join(" and ")}${box.name.trim() === "" ? "" : `, ${box.name}`}`;
  }

  function choose(on: EditBox) {
    const other = on.box.numbers.find((n) => n !== joining);
    if (joining !== null && other !== undefined) {
      join(joining, other);
      return;
    }
    joining = null;
    edit.selected = on.id;
  }

  function chooseQuestion(number: number) {
    if (joining !== null && joining !== number) {
      join(joining, number);
      return;
    }
    joining = null;
    edit.selected = edit.questions.find((q) => q.number === number)?.boxes[0]?.id ?? null;
  }

  async function focusQuestion(number: number) {
    await tick();
    root.querySelector<HTMLElement>(`[data-question="${String(number)}"] [data-number]`)?.focus();
  }

  /** Wait for a question to join to `number`: on to one that can be, as the button pressed goes. */
  function startJoining(number: number) {
    joining = number;
    const numbers = edit.questions.map((q) => q.number);
    const next = numbers[numbers.indexOf(number) + 1] ?? numbers.find((n) => n !== number);
    if (next !== undefined) {
      void focusQuestion(next);
    }
  }

  /** Back to the button that began it. */
  async function stopJoining() {
    const number = joining;
    joining = null;
    await tick();
    root.querySelector<HTMLElement>(`[data-question="${String(number)}"] [data-join]`)?.focus();
  }

  function separate(number: number) {
    edit.separate(number);
    void focusQuestion(number);
  }

  function join(first: number, other: number) {
    joining = null;
    const kept = edit.keptOf(first, other);
    const gone = kept === first ? other : first;
    // Found again by a box, as a new card's questions close up into other numbers.
    const boxes = new Set(edit.questions.find((q) => q.number === kept)?.boxes.map((b) => b.id));
    const act = () => {
      edit.join(kept, gone);
      const now = edit.questions.find((q) => q.boxes.some((b) => boxes.has(b.id)));
      edit.selected = now?.boxes[0]?.id ?? null;
      if (now) {
        void focusQuestion(now.number);
      }
    };
    if (edit.isStudied(gone)) {
      asking = { title: `Join questions ${String(kept)} and ${String(gone)}?`, body: `You've studied both. As one question they carry on from what you know of ${String(kept)}.`, label: "Join", act };
    } else {
      act();
    }
  }

  /** Do `act`, which leaves the questions `gone` with no box, asking first when they have been studied. */
  function removing(gone: readonly number[], act: () => void) {
    if (gone.length === 0) {
      act();
      return;
    }
    const names = edit.questions.filter((q) => gone.includes(q.number)).map((q) => q.name || `question ${String(q.number)}`);
    asking = {
      title: `Remove ${names.join(" and ")}?`,
      body: `You've studied ${gone.length === 1 ? "this question. It won't" : "these questions. They won't"} be asked any more.`,
      label: "Remove",
      act,
    };
  }

  export function undo() {
    removing(edit.lostToUndo(), () => edit.undo());
  }

  /** The focus was on what has gone: on to `next`, or to where a box is made. */
  async function focusAfter(next: () => HTMLElement | null | undefined) {
    await tick();
    if (!root.contains(document.activeElement)) {
      (next() ?? root.querySelector<HTMLElement>("[data-put]"))?.focus({ preventScroll: true });
    }
  }

  function removeQuestion(number: number) {
    const at = edit.questions.findIndex((q) => q.number === number);
    removing(edit.isStudied(number) ? [number] : [], () => {
      joining = null;
      edit.remove(number);
      void focusAfter(() => [...root.querySelectorAll<HTMLElement>("[data-remove]")][Math.min(at, edit.questions.length - 1)]);
    });
  }

  function removeBox(box: number) {
    const at = edit.boxes.findIndex((b) => b.id === box);
    removing(edit.lostWith([box]), () => {
      joining = null;
      edit.removeBox(box);
      void focusAfter(() => [...root.querySelectorAll<HTMLElement>("[data-box]")][Math.min(at, edit.boxes.length - 1)]);
    });
  }

  function put() {
    void focusBox(edit.add(desk.draws, middleOf(desk.view, desk.room)));
  }

  const ARROWS: Record<string, readonly [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };

  function onkeydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement;
    const command = event.metaKey || event.ctrlKey;
    // The question's own keys are the field's.
    if (target.closest(".cm-editor")) {
      return;
    }
    if (command && event.key === "Enter") {
      event.preventDefault();
      onsave();
      return;
    }
    if (command && !event.shiftKey && event.key.toLowerCase() === "z" && !(target instanceof HTMLInputElement)) {
      event.preventDefault();
      undo();
      return;
    }
    const on = edit.boxes.find((b) => String(b.id) === target.dataset["box"]);
    if (!on || command || event.altKey) {
      return;
    }
    const arrow = ARROWS[event.key];
    if (arrow) {
      event.preventDefault();
      const [x, y] = arrow.map((n) => (n * STEP) / desk.view.z) as [number, number];
      edit.selected = on.id;
      if (event.shiftKey && on.box.form !== "text") {
        edit.place(on.id, sizedBy(on.box, x, y, shape));
      } else {
        edit.place(on.id, movedBy(on.box, x, y));
      }
    } else if (event.key === "Delete" || event.key === "Backspace") {
      event.preventDefault();
      removeBox(on.id);
    }
  }

  /** Escape while joining only stops that, wherever the focus is: it would leave the page. */
  function escaped(event: KeyboardEvent) {
    if (event.key === "Escape" && joining !== null && root.offsetParent !== null && !root.closest("[inert]")) {
      event.preventDefault();
      event.stopPropagation();
      void stopJoining();
    }
  }

  /** Reached by a key, a box out of sight is brought into it. */
  function reached(event: FocusEvent & { currentTarget: HTMLElement }, { box }: EditBox) {
    if (event.currentTarget.matches(":focus-visible")) {
      desk.show(box, motion.reduced);
    }
  }

  const imageOf = (files: FileList | undefined | null) => (onpick ? [...(files ?? [])][0] : undefined);

  /** A picture pasted with the cursor nowhere, or anywhere here but in a field. */
  function pasted(event: ClipboardEvent) {
    const here = event.target === document.body || root.contains(event.target as Node);
    const file = imageOf(event.clipboardData?.files);
    // A name takes the words copied with a picture, as from a spreadsheet.
    const typing = event.target instanceof HTMLInputElement;
    // One being left still shows as it slides away.
    if (event.defaultPrevented || !file || !here || typing || root.offsetParent === null || root.closest("[inert]")) {
      return;
    }
    event.preventDefault();
    onfile(file);
  }

  function over(event: DragEvent) {
    if (onpick && event.dataTransfer?.types.includes("Files")) {
      event.preventDefault();
      dropping = true;
    }
  }

  function dropped(event: DragEvent) {
    dropping = false;
    const file = imageOf(event.dataTransfer?.files);
    if (!event.defaultPrevented && file) {
      event.preventDefault();
      onfile(file);
    }
  }
</script>

<svelte:window onpaste={pasted} onkeydowncapture={escaped} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="picture-editor" class:dropping data-picture-editor bind:this={root} {onkeydown} ondragover={over} ondragleave={() => (dropping = false)} ondrop={dropped}>
  <div class="cols" class:beside={listed}>
    <div class="main">
      <FieldEditor name="front" label="Question" aside="optional" value={edit.question} {live} {hooks} {startFocused} onchange={(text) => edit.setQuestion(text)} {onfocus} {onrefused} />
      <div class="over">
        <span class="cap" id="{id}-picture">Picture</span>
        {#if edit.image && onpick}<button type="button" class="quiet change" onclick={onpick}>Change picture</button>{/if}
      </div>
      {#if edit.image}
        <PictureFrame
          {src}
          alt={edit.image.alt}
          view={desk.view}
          glides={desk.glides}
          draws
          onshape={(s) => (shape = s)}
          onroom={(room) => desk.fit(room)}
          role="group"
          aria-labelledby="{id}-picture"
          {@attach zooming}
          {@attach drawing}
        >
          {#each edit.boxes as on (on.id)}
            {@const { box } = on}
            {@const chosen = on.id === edit.selected}
            <button
              type="button"
              class="box"
              class:label={box.form === "text"}
              class:chosen
              class:inside={box.top < 0.05}
              data-box={on.id}
              aria-pressed={chosen}
              aria-label={says(on)}
              aria-describedby="{id}-keys"
              onclick={() => choose(on)}
              onfocus={(event) => reached(event, on)}
              style:left="{box.left * 100}%"
              style:top="{box.top * 100}%"
              style:width={box.form === "text" ? undefined : `${String(box.width * 100)}%`}
              style:height={box.form === "text" ? undefined : `${String(box.height * 100)}%`}
              style:font-size={box.form === "text" ? `${String(box.height * 100)}cqh` : undefined}
              style:transform={box.turn === 0 ? undefined : `rotate(${String(box.turn)}deg)`}
            >
              {#if box.form === "text"}{box.name}{:else}<BoxShape form={box.form} points={box.points.join(" ")} />{/if}
              {#if box.numbers.length > 0}<span class="tag">{box.numbers.join(", ")}</span>{/if}
              {#if chosen && box.form !== "text"}<span class="grip" data-grip></span>{/if}
            </button>
          {/each}
        </PictureFrame>
        <button type="button" class="put" data-put onclick={put}>Put {desk.draws === "rect" ? "a box" : "an oval"} in the middle</button>
        <p class="unseen" id="{id}-keys">Arrow keys move it, with Shift they size it, and Delete takes it out.</p>
        <div class="covers">
          <span class="cap" id="{id}-covers">While asking, cover</span>
          <Choices
            choices={[[1, "Every label"], [0, "Only the one asked"]]}
            isOn={(all) => edit.covers !== null && edit.covers === (all === 1)}
            onchoose={(all) => edit.coverAll(all === 1)}
            aria-labelledby="{id}-covers"
          />
        </div>
        <p class="hint" aria-live="polite" data-picture-hint>
          {#if joining !== null}
            Choose the question to join to {joining}. <button type="button" class="link" onclick={() => void stopJoining()}>Cancel</button>
          {:else}
            Drag to cover a label. Drag a box to move it. <span class="fingers">Two fingers zoom and move the picture.</span>
          {/if}
        </p>
      {:else if onpick}
        <div class="none">
          <button type="button" class="pick" onclick={onpick}><Icon name="picture" />Choose a picture</button>
          <span class="hint paste">Or paste one, or drop one here.</span>
        </div>
      {:else}
        <p class="hint">Pictures can't be added here.</p>
      {/if}
    </div>
    {#if listed}
      <PictureQuestions
        {edit}
        {joining}
        onchoose={chooseQuestion}
        onjoin={startJoining}
        onseparate={separate}
        onremove={removeQuestion}
        onremovebox={removeBox}
        ontyping={(typing) => (desk.typing = typing)}
      />
    {/if}
  </div>
</div>

{#if asking}
  {@const now = asking}
  <AskDialog title={now.title} body={now.body} answers={[{ label: now.label, kind: "danger", act: () => Promise.resolve(now.act()) }]} onclose={() => (asking = null)} />
{/if}

<style>
  .picture-editor {
    --picture-gap: 0;
    container-type: inline-size;
    border-radius: 6px;
  }

  .dropping {
    outline: 2px dashed var(--line);
    outline-offset: 0.5rem;
  }

  .cols {
    display: grid;
    gap: 1rem;
  }

  @container (min-width: 42rem) {
    .beside {
      grid-template-columns: minmax(0, 1.75fr) minmax(13.75rem, 1fr);
      gap: 1.25rem;
      align-items: start;
    }
  }

  .main {
    min-width: 0;
  }

  .over {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    margin: 1rem 0 0.5rem;
  }

  .cap {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .box {
    --fill: color-mix(in srgb, var(--picture-cover) 72%, transparent);
    --edge: 2px;
    --edge-colour: var(--picture-cover-edge);
    position: absolute;
    display: block;
    padding: 0;
    border: 0;
    background: none;
    color: var(--picture-ink);
    font: inherit;
    line-height: 1;
    transform-origin: 0 0;
    cursor: move;
    touch-action: none;
  }

  .box:focus-visible {
    outline: calc(2px / var(--z)) solid var(--picture-ink);
    outline-offset: calc(3px / var(--z));
  }

  .chosen {
    --edge-colour: var(--picture-ink);
    z-index: 1;
  }

  .label {
    padding: 0 0.15em;
    background: var(--picture-paper);
    white-space: nowrap;
  }

  .label.chosen {
    box-shadow: 0 0 0 calc(2px / var(--z)) var(--picture-ink);
  }

  .tag {
    position: absolute;
    left: 0;
    bottom: 100%;
    min-width: calc(1.125rem / var(--z));
    padding: calc(0.1875rem / var(--z)) calc(0.25rem / var(--z));
    border-radius: calc(4px / var(--z)) calc(4px / var(--z)) 0 0;
    background: var(--picture-ink);
    color: var(--picture-paper);
    font-size: calc(0.75rem / var(--z));
    font-weight: 600;
    text-align: center;
  }

  /* A phone's picture is small: its marks hide less of it. */
  :global(.app:not(.wide)) .box {
    --edge: 1.5px;
  }

  :global(.app:not(.wide)) .tag {
    min-width: calc(0.875rem / var(--z));
    padding: calc(0.125rem / var(--z)) calc(0.1875rem / var(--z));
    font-size: calc(0.625rem / var(--z));
  }

  /* At the picture's top, where above it would be cut off. */
  .inside .tag {
    bottom: auto;
    top: 0;
    border-radius: 0 0 calc(4px / var(--z)) 0;
  }

  .grip {
    position: absolute;
    right: calc(-8px / var(--z));
    bottom: calc(-8px / var(--z));
    width: calc(16px / var(--z));
    height: calc(16px / var(--z));
    border: calc(2px / var(--z)) solid var(--picture-paper);
    border-radius: 50%;
    background: var(--picture-ink);
    cursor: nwse-resize;
  }

  /* Easier to press than it looks, reaching out from the box rather than over it. */
  .grip::after {
    content: "";
    position: absolute;
    inset: calc(-4px / var(--z)) calc(-16px / var(--z)) calc(-16px / var(--z)) calc(-4px / var(--z));
  }

  .covers {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem 0.75rem;
    margin-top: 0.75rem;
  }

  .hint {
    margin: 0.625rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
  }

  :global(.app.wide) .fingers,
  :global(.app.wide) .change,
  :global(.app:not(.wide)) .paste {
    display: none;
  }

  .none {
    display: grid;
    justify-items: center;
    gap: 0.25rem;
    padding: 2.5rem 1rem;
    border-radius: 6px;
    background: var(--sunk);
  }

  .pick {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    min-height: 2.75rem;
    padding: 0 1.125rem;
    border: 0;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }

  .quiet,
  .link {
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

  .change {
    min-height: 2.75rem;
    margin-block: -0.75rem;
  }

  /* For the keyboard and screen readers, which can't drag: seen once it has the focus. */
  .put {
    margin-top: 0.5rem;
    min-height: 2.25rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    font: inherit;
    font-size: 0.875rem;
    font-weight: 600;
  }

  .put:not(:focus-visible),
  .unseen {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    padding: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
