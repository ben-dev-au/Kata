<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Review: a full page that grows out of the button pressed. A card at a
     time on its pile; grading shows the next at once while the answer is
     written behind. Escape shrinks it back into the button. "Edit this
     card" opens the editor in its place, and Done shows the card changed. -->
<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { answersWaiting, type EditableCard, type Grade, type NextDue, type StudyPrompt, type Waiting } from "../core/api";
  import { notSavedYet, SAVING_FIRST } from "../nav/answers-waiting";
  import CardEditor from "../editor/CardEditor.svelte";
  import { growFrom, shrinkInto } from "../motion/grow";
  import "./acts.css";
  import { useApp } from "../nav/context";
  import Icon from "../nav/Icon.svelte";
  import Menu from "../nav/Menu.svelte";
  import type { Feel } from "./drag";
  import ChoiceActs from "./ChoiceActs.svelte";
  import Done from "./Done.svelte";
  import { readSince, stampDate } from "./finish-date";
  import FlipActs from "./FlipActs.svelte";
  import MatchBoard from "./MatchBoard.svelte";
  import { flyAway } from "./fly";
  import Peeks from "./Peeks.svelte";
  import Pile from "./Pile.svelte";
  import { practiceGrade, Session } from "./session.svelte";
  import TypedActs from "./TypedActs.svelte";

  const { review, motion, library, study } = useApp();
  const session = new Session(library.core, (ask) => library.askToday(ask));
  // An answer's time leaves out time with Kata out of sight.
  $effect(() => session.watchSight());
  const scope = review.scope;
  const mode = review.mode;
  /** Modes graded by the buttons, a key or a drag; the others by what was typed or picked. */
  const flips = mode === "flip" || mode === "cram";
  /** The practice modes (decision 49): their done card counts right first time. */
  const practice = mode === "typed" || mode === "multiple_choice" || mode === "match";
  /** A match board answers its cards in any order, so there is no last card to undo or skip. */
  const inTurn = mode !== "match";
  /** Pairs on a match board: six on wide screens, four on phones (decision 51). */
  const PAIRS_WIDE = 6;
  const PAIRS_NARROW = 4;

  const HINT = "or drag the card left or right";
  /** The keys that grade, by how many grading buttons there are. */
  const KEYS: Readonly<Record<2 | 4, Readonly<Record<string, Grade>>>> = {
    2: { "1": "again", "2": "good", ArrowLeft: "again", ArrowRight: "good" },
    4: { "1": "again", "2": "hard", "3": "good", "4": "easy", ArrowLeft: "again", ArrowRight: "good" },
  };

  let layer: HTMLElement;
  let content: HTMLElement;
  let stage: HTMLElement;
  let card: HTMLElement | undefined = $state();
  let closer: HTMLButtonElement;
  let closing = false;
  /** The card being edited, in the editor shown instead of the pile. */
  let editing = $state.raw<EditableCard | null>(null);
  let editor = $state<ReturnType<typeof CardEditor>>();
  let editProblem = $state("");
  let opened = $state<"opening" | "open" | "failed" | "waiting">("opening");
  /** Answers that can't be saved yet, while the session waits for them to begin. */
  let waitingAnswers = $state<Waiting>({ answers: 0, elsewhere: false, unlocked: 0 });
  /**
   * A Try again is under way: pressed again, it would save and read twice
   * over. Said with `aria-disabled`, never `disabled`, which would drop the
   * focus on it.
   */
  let retrying = $state(false);
  let revealed = $state(false);
  let lit = $state<Grade | null>(null);
  let hint = $state(HINT);
  /** When the next review is due, read once the session is done and written. */
  let next = $state<NextDue | null>(null);
  let minutes = $state(1);
  /** When the session finished (the clock's time), so only a library read asked since can stand in for its date; `null` until it has. */
  let finishedAt = $state<number | null>(null);
  /** The library's date at the finish, when its day still held then; `null` past a midnight or a zone change. */
  let heldAtFinish = $state<number | null>(null);
  /** Whether the session's finish has settled: its own date read, or that read failed. */
  let finishSettled = $state(false);
  /**
   * The date the Done stamp shows: the library's when its day held at the
   * finish, else the core's day when the session's summary was read at its
   * end, or only once that read has failed, the first day the library was
   * asked for after the finish. Never a day asked for before a midnight that
   * has passed.
   */
  const finishedOn = $derived(
    stampDate({
      held: heldAtFinish,
      session: session.finishedOn,
      settled: finishSettled,
      readSince: readSince(finishedAt, library.day.now, library.date),
    }),
  );
  let finished = false;
  /** Bumped each time the done card is read, so a late read for an earlier one is dropped. */
  let reads = 0;

  $effect(() => {
    if (opened !== "open") {
      return;
    }
    // Undone from the done card: read its time and date again once it's done again.
    if (!session.done) {
      if (finished) {
        finished = false;
        reads += 1;
        next = null;
        finishedAt = null;
        heldAtFinish = null;
        finishSettled = false;
      }
      return;
    }
    if (session.summary.answered === 0 || finished) {
      return;
    }
    finished = true;
    finishedAt = Date.now();
    heldAtFinish = untrack(() => (library.dayHolds() ? library.date : null));
    minutes = Math.max(1, Math.round((performance.now() - session.began) / 60_000));
    const read = ++reads;
    void session.settled().then(() => {
      if (read === reads) {
        finishSettled = true;
      }
    });
    if (!practice) {
      void session
        .settled()
        .then(() => library.nextDue(scope))
        .then((at) => {
          if (read === reads) {
            next = at;
          }
        })
        .catch(() => undefined);
    }
  });

  /** The match board in play; empty between boards. */
  let board = $state.raw<readonly StudyPrompt[]>([]);
  /** A match board is showing: the stage then lets it scroll. */
  const matching = $derived(opened === "open" && mode === "match" && board.length > 0);

  // A new board once the last is done and there are cards to ask.
  $effect(() => {
    if (mode === "match" && opened === "open" && board.length === 0 && session.current) {
      board = session.upcoming(matchMedia("(min-width: 760px)").matches ? PAIRS_WIDE : PAIRS_NARROW);
    }
  });

  function matched(prompt: StudyPrompt, right: boolean) {
    session.answer(practiceGrade(right), prompt);
  }

  /** What the match board last said: kept here, so it outlives a board and is heard. */
  let said = $state("");

  /** Say `words`, emptying the line first, so the same words twice are heard twice. */
  async function say(words: string) {
    said = "";
    await tick();
    said = words;
  }

  const what = $derived(scope.kind === "all" ? "Today" : (library.deck(scope.deck)?.name ?? ""));
  const current = $derived(session.current);
  /** What is asked of which card; empty once there is nothing left to ask. */
  const asking = $derived(current ? `${current.view.prompt.card} ${current.view.prompt.key}` : "");
  /** A deleted card was just added again: said over the card that took its place, until the next move. */
  let added = $state(false);
  const addedWords = $derived(added ? "Added as a new card." : "");
  const deckName = $derived(scope.kind === "all" && current ? (library.deck(current.view.deck)?.name ?? "") : null);

  async function begin() {
    opened = "opening";
    try {
      await library.askToday((day) => session.start({ scope, mode, day, cards: study.cards[mode], ask: review.ask }));
      opened = "open";
      await tick();
      focusAct();
    } catch (error) {
      const waiting = answersWaiting(error);
      if (waiting === null) {
        opened = "failed";
        return;
      }
      // Begun now, the session would offer cards already answered.
      waitingAnswers = waiting;
      opened = "waiting";
    }
  }

  /** Try again: save the answers waiting, then begin. */
  async function saveThenBegin() {
    if (retrying) {
      return;
    }
    retrying = true;
    try {
      await library.core.retryWrites().catch(() => undefined);
      await begin();
    } finally {
      retrying = false;
    }
    await tick();
    if (opened === "waiting") {
      layer.querySelector<HTMLElement>("[data-answers-waiting] button")?.focus();
    }
  }

  onMount(() => {
    const from = review.from;
    if (from && !motion.reduced) {
      growFrom(layer, content, from.getBoundingClientRect());
    }
    closer.focus();
    void begin();
  });

  /** Put focus on what comes next, if it was in review (or nowhere). */
  function focusAct() {
    const active = document.activeElement;
    if (active && active !== document.body && !layer.contains(active)) {
      return;
    }
    // The first thing to answer with: the answer field, "Show answer", or the first option.
    const next = layer.querySelector<HTMLElement>(".acts input, [data-show], [data-option]") ?? card ?? null;
    next?.focus({ preventScroll: true });
  }

  function show() {
    if (revealed || !current) {
      return;
    }
    revealed = true;
    void tick().then(() => {
      if (document.activeElement === document.body || !document.activeElement) {
        card?.focus({ preventScroll: true });
      }
    });
  }

  function onfeel(feel: Feel) {
    lit = feel.far ? (feel.side > 0 ? "good" : "again") : null;
    hint = !feel.far ? HINT : feel.side > 0 ? "Let go for Good" : "Let go for Again";
  }

  /** A practice verdict, once its Continue is pressed: right first time is Good. */
  function practised(rightFirstTry: boolean) {
    grade(practiceGrade(rightFirstTry));
  }

  /** Set `shown` aside ungraded: it was deleted, or changed so it can't be typed. Only while it is the card on screen. */
  function drop(shown: StudyPrompt) {
    if (shown !== current || waiting) {
      return;
    }
    session.drop(shown);
    revealed = false;
    added = false;
    void tick().then(focusAct);
  }

  function grade(given: Grade) {
    if (!revealed || !current) {
      return;
    }
    if (card && !motion.reduced) {
      flyAway(card, stage, given);
    }
    session.answer(given);
    revealed = false;
    added = false;
    lit = null;
    hint = HINT;
    void tick().then(focusAct);
  }

  function undo() {
    if (!inTurn || !session.canUndo) {
      return;
    }
    session.undo();
    revealed = false;
    added = false;
    void tick().then(focusAct);
  }

  function skip() {
    session.skip();
    revealed = false;
    added = false;
    void tick().then(focusAct);
  }

  /** Asked to close while an answer isn't saved: say so, and offer to try again. */
  let unsaved = $state(false);
  /** Asked to close while an answer is being written: closing waits for it. */
  let waiting = $state(false);

  // Once everything is saved, the question is answered: a later failure only says so.
  $effect(() => {
    if (session.saving === "idle") {
      unsaved = false;
      still = "";
    }
  });

  /** Close, unless an answer isn't saved: then ask first, unless `anyway`. */
  async function close(anyway = false) {
    if (closing) {
      return;
    }
    // An answer still being written may yet fail: wait for it (saying so), then decide.
    if (!anyway && session.saving === "saving") {
      waiting = true;
      // Not on "Close anyway": a habitual Space or Enter would press it.
      closer.focus({ preventScroll: true });
      await session.settled();
      waiting = false;
      if (closing) {
        return;
      }
    }
    if (session.saving === "failed" && !anyway) {
      unsaved = true;
      await tick();
      layer.querySelector<HTMLElement>("[data-unsaved] button")?.focus({ preventScroll: true });
      return;
    }
    closing = true;
    // Closed while still growing: shrink from where it is now, not from full size.
    for (const animation of layer.getAnimations({ subtree: true })) {
      animation.finish();
    }
    const from = review.from;
    if (!motion.reduced) {
      await shrinkInto(layer, content, from?.isConnected ? from.getBoundingClientRect() : null);
    }
    // Read the library again once the answers are written, so every count is
    // true: after the shrink, so the screen it lands on isn't redrawn under it.
    void session.settled().then(() => library.settle());
    review.closed();
  }

  /** Read the page that failed again, then put focus on the next card, or back on Try again if it fails again. */
  async function readAgain() {
    if (retrying) {
      return;
    }
    retrying = true;
    try {
      await session.retry();
    } finally {
      retrying = false;
    }
    await tick();
    if (session.readFailed) {
      layer.querySelector<HTMLElement>("[data-read-failed] button, [data-answers-waiting] button")?.focus();
    } else {
      focusAct();
    }
  }

  /** What the saving notes say, for the live region and the note on screen alike. */
  const savingWords = $derived(
    waiting ? "Saving your last answer, then closing." : !unsaved && session.saving === "failed" ? "Your last answer isn't saved yet." : "",
  );

  /** Said in the closing question once Try again fails again; emptied first, so each failure is heard. */
  let still = $state("");

  /** Try the unsaved answers again; close once they are written. */
  async function saveThenClose() {
    still = "";
    void session.retry();
    await session.settled();
    if (session.saving !== "failed") {
      await close();
      return;
    }
    still = "";
    await tick();
    still = "Still not saved.";
  }

  function typing(target: EventTarget | null): boolean {
    return target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;
  }

  /** Open the card on screen in the editor; a card deleted elsewhere is set aside. */
  async function editCurrent() {
    const shown = current;
    if (!shown) {
      return;
    }
    editProblem = "";
    added = false;
    try {
      const card = await library.core.cardForEdit(shown.view.prompt.card);
      if (card) {
        editing = card;
      } else {
        session.drop(shown);
      }
    } catch (error) {
      const waiting = answersWaiting(error);
      editProblem = waiting === null ? "Kata couldn't open this card. Try again." : `Kata saves your last answers before it opens a card. ${notSavedYet(waiting)}`;
    }
  }

  /** Done: save the edit, then ask the card as it now is. Unsaved work stays until a choice is made. */
  async function doneEditing(anyway = false) {
    const card = editing;
    if (!card) {
      return;
    }
    if (!anyway && editor && !(await editor.finish(() => void doneEditing(true)))) {
      return;
    }
    // Closed another way while this waited: an editor opened since isn't this one's to close.
    if (editing !== card) {
      return;
    }
    editing = null;
    try {
      const fresh = await library.core.studyCard(card.id, mode);
      const before = asking;
      session.refreshCard(card.id, fresh);
      // Set aside, the one that takes its place comes with its answer hidden.
      if (asking !== before) {
        revealed = false;
      }
    } catch {
      // Asked as it was: the edit is saved and shows next session.
    }
    await tick();
    stage.querySelector<HTMLElement>("button:not([disabled])")?.focus();
  }

  /** The card edited was gone and is added as a new one: its editor saves nothing more, so it closes. */
  async function readded() {
    await doneEditing(true);
    added = true;
  }

  function onkeydown(event: KeyboardEvent) {
    const command = event.metaKey || event.ctrlKey;
    // The editor takes every key; Escape it didn't use (to drop a selection or leave a field) is Done.
    if (editing) {
      if (event.key === "Escape" && !command && !event.defaultPrevented) {
        event.preventDefault();
        void doneEditing();
      }
      return;
    }
    if (event.key === "Escape" && !command) {
      event.preventDefault();
      void close();
      return;
    }
    // Nothing is answered, undone or skipped while closing waits for a save.
    if (waiting) {
      return;
    }
    if (command && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "z") {
      // In a field, it undoes typing, as in any field.
      if (!typing(event.target)) {
        event.preventDefault();
        undo();
      }
      return;
    }
    // A key held down answers one card, not every card behind it: nor
    // does it press the next card's button when it is let go.
    if (event.repeat && (event.key === " " || event.key === "Enter") && !typing(event.target)) {
      event.preventDefault();
      return;
    }
    if (command || event.altKey || event.repeat || opened !== "open" || !current) {
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    if (!flips || target?.closest("[role=menu]")) {
      return;
    }
    const onButton = target?.closest("button");
    if (event.key === " " || event.key === "Enter") {
      // Grade buttons answer to their own Space and Enter; "Show answer" is shown here.
      if (!revealed && (!onButton || onButton.hasAttribute("data-show"))) {
        event.preventDefault();
        show();
      }
      return;
    }
    const given = KEYS[study.buttons][event.key];
    if (given && revealed) {
      event.preventDefault();
      grade(given);
    }
  }
</script>

<svelte:window {onkeydown} />

<!-- In place of the cards while answers can't be saved yet: reading on would offer them again. -->
{#snippet savingFirst(waiting: Waiting, onretry: () => void)}
  <div class="note" role="alert" data-answers-waiting>
    <p class="done">{SAVING_FIRST}</p>
    <p class="muted">{notSavedYet(waiting)}</p>
    <button class="btn" aria-disabled={retrying || undefined} onclick={onretry}>Try again</button>
  </div>
{/snippet}

<div class="review" data-review role="dialog" aria-modal="true" aria-labelledby="review-title" bind:this={layer}>
  <Peeks decks={library.decks.filter((d) => scope.kind === "all" || d.id !== scope.deck)} />
  <div class="content" bind:this={content}>
    <header class="top" inert={editing !== null}>
      <button class="round" data-review-close aria-label="Close" bind:this={closer} onclick={() => void close()}><Icon name="close" /></button>
      <div class="title">
        <p class="what" data-review-what dir="auto">{what}</p>
        <h1 id="review-title">{review.title}</h1>
      </div>
      <span class="left" data-left aria-live="polite">{opened === "open" && !session.done ? `${String(session.left)} left` : ""}</span>
      <Menu label="Session menu" icon="more">
        {#snippet items(hide)}
          <button
            role="menuitem"
            disabled={!inTurn || waiting || !session.canSkip}
            onclick={() => {
              hide(false);
              skip();
            }}>Skip for now</button
          >
          <button
            role="menuitem"
            disabled={!inTurn || waiting || !session.canUndo}
            onclick={() => {
              hide(false);
              undo();
            }}>Undo</button
          >
          <button
            role="menuitem"
            disabled={!inTurn || waiting || !current}
            onclick={() => {
              hide(false);
              void editCurrent();
            }}>Edit this card</button
          >
          {#if mode === "typed"}
            <button
              role="menuitemcheckbox"
              aria-checked={study.accents === "count"}
              disabled={waiting}
              onclick={() => {
                hide(false);
                study.accents = study.accents === "count" ? "ignore" : "count";
              }}>Accents count</button
            >
            <button
              role="menuitemcheckbox"
              aria-checked={study.retry}
              disabled={waiting}
              onclick={() => {
                hide(false);
                study.retry = !study.retry;
              }}>Retry a wrong typed answer</button
            >
          {/if}
        {/snippet}
      </Menu>
    </header>

    {#if editing}
      <section class="sheet" data-review-editor aria-labelledby="edit-card">
        <div class="sheet-head">
          <h2 id="edit-card">Edit card</h2>
          <button class="btn primary" onclick={() => void doneEditing()}>Done</button>
        </div>
        <CardEditor bind:this={editor} deck={editing.deck} card={editing} onreadded={() => void readded()} onleft={() => void doneEditing(true)} />
      </section>
    {/if}
    <div class="stage" class:away={editing} class:matching inert={waiting} bind:this={stage}>
      {#if opened === "failed"}
        <div class="note" role="alert">
          <p>Your cards couldn't be read.</p>
          <button class="btn" onclick={begin}>Try again</button>
        </div>
      {:else if opened === "waiting"}
        {@render savingFirst(waitingAnswers, () => void saveThenBegin())}
      {:else if matching}
        {#key board}
          <MatchBoard prompts={board} reduced={motion.reduced} onmatch={matched} onsay={say} ondone={() => (board = [])} />
        {/key}
      {:else if opened === "open" && current && mode !== "match"}
        {#if session.note}<p class="time-note" role="status" data-time-note>{session.note}</p>{/if}
        <Pile prompt={current} left={session.left} {revealed} {deckName} reduced={motion.reduced} draggable={flips} frozen={waiting} {onfeel} ongrade={grade} bind:card />
      {:else if opened === "open" && !current && !session.readFailed && !session.done}
        <p class="note muted" role="status" data-reading>Reading your next cards.</p>
      {:else if opened === "open" && !current && session.waiting !== null}
        {@render savingFirst(session.waiting, () => void readAgain())}
      {:else if opened === "open" && !current && session.readFailed}
        <div class="note" role="alert" data-read-failed>
          <p class="done">Your next cards couldn't be read.</p>
          <button class="btn" aria-disabled={retrying || undefined} onclick={readAgain}>Try again</button>
        </div>
      {:else if opened === "open" && session.done && session.summary.answered > 0}
        <Done {practice} everyDeck={scope.kind === "all"} early={session.endedEarly !== null} name={what} summary={session.summary} {minutes} {next} date={finishedOn} reduced={motion.reduced} />
      {:else if opened === "open" && session.done}
        <div class="note">
          <p class="done">Nothing to study here</p>
          <p class="muted">No cards are due.</p>
        </div>
      {/if}
      {#if mode === "match" && opened === "open"}
        <p class="status" role="status" data-match-status>{said}</p>
      {/if}
    </div>

    <div class="acts" class:away={editing}>
      <!-- Always here, so what comes into it is heard; words only, so its buttons aren't read out with it. -->
      <p class="unseen" role="status" data-review-status>{savingWords || addedWords}</p>
      {#if addedWords}<p class="saving" aria-hidden="true" data-added-again>{addedWords}</p>{/if}
      {#if editProblem}<p class="saving" role="alert" data-edit-failed>{editProblem}</p>{/if}
      {#if waiting}
        <p class="saving" data-closing>
          <span aria-hidden="true">{savingWords}</span>
          <button class="link" onclick={() => void close(true)}>Close anyway</button>
        </p>
      {:else if !unsaved && session.saving === "failed"}
        <p class="saving" data-saving-failed>
          <span aria-hidden="true">{savingWords}</span>
          <button class="link" onclick={() => void session.retry()}>Try again</button>
        </p>
      {/if}
      <!-- Kept while Try again is under way, so focus stays on it if it fails again. -->
      {#if !waiting && unsaved && session.saving !== "idle"}
        <p class="saving" role="alert" data-unsaved>
          Your last answer isn't saved, so closing now loses it. {still}
          <button class="link" onclick={saveThenClose}>Try again</button>
          <button class="link" onclick={() => void close(true)}>Close anyway</button>
        </p>
      {/if}
      <!-- Kept, not removed, while closing waits: a wrong try is still remembered after. -->
      <div class="controls" inert={waiting}>
      {#if opened === "open" && current && mode === "typed"}
        {#key current}
          <!-- Made again for each card: a check that comes back once its card has gone changes nothing. -->
          <TypedActs
            card={current}
            retry={study.retry}
            check={(given) => library.core.checkTyped(current.view.prompt, given, study.accents)}
            onreveal={(shown) => {
              if (shown === current) {
                show();
              }
            }}
            oncontinue={(right, shown) => {
              if (shown === current) {
                practised(right);
              }
            }}
            ondrop={drop}
          />
        {/key}
      {:else if opened === "open" && current && mode === "multiple_choice"}
        {#key current}
          <ChoiceActs options={current.options} answer={current.answer ?? ""} onreveal={show} oncontinue={practised} />
        {/key}
      {:else if opened === "open" && current && flips}
        <FlipActs {revealed} buttons={study.buttons} {lit} {hint} onshow={show} ongrade={grade} />
      {:else if opened === "open" && session.done}
        <button class="btn primary full" onclick={() => void close()}>Back to {scope.kind === "all" ? "Today" : "the deck"}</button>
      {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .review {
    position: fixed;
    inset: 0;
    z-index: 30;
    transform-origin: 0 0;
    background: var(--bg);
  }

  /* Only groups the answer controls, so they can be made inert together. */
  .controls {
    display: contents;
  }

  .content {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    padding-top: env(safe-area-inset-top);
    padding-bottom: env(safe-area-inset-bottom);
  }

  .top {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 0.5rem;
    min-height: 3rem;
    padding: 0.5rem 0.75rem 0 0.5rem;
  }

  .round {
    display: inline-grid;
    place-items: center;
    width: 2.75rem;
    height: 2.75rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--ink);
    cursor: pointer;
  }

  .title {
    display: grid;
    text-align: center;
    line-height: 1.25;
    min-width: 0;
  }

  .what {
    margin: 0;
    overflow: hidden;
    font-weight: 600;
    font-size: 0.9375rem;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  h1 {
    margin: 0;
    color: var(--muted);
    font-weight: 400;
    font-size: 0.78125rem;
  }

  .left {
    color: var(--muted);
    font-size: 0.875rem;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    padding: 0.625rem 1rem 0;
  }

  .acts {
    display: grid;
    gap: 0.5rem;
    padding: 0.625rem 1rem 1.375rem;
  }

  /* A match board taller than the room left scrolls inside the stage, which
     gives up its own height to make that room. */
  .stage.matching:not(.away) {
    display: flex;
    flex-direction: column;
    flex-shrink: 1;
  }

  /* Said once, over the next card: the day's time is used, and the session goes on. */
  .time-note {
    margin: 0 0 0.625rem;
    color: var(--muted);
    font-size: 0.9375rem;
    text-align: center;
  }

  .note {
    display: grid;
    gap: 0.5rem;
    justify-items: start;
    padding: 1.5rem 0.5rem;
  }

  .note p {
    margin: 0;
  }

  .done {
    font-weight: 700;
    font-size: 1.6875rem;
    line-height: 1.15;
  }

  .muted {
    color: var(--muted);
  }

  /* Heard, not seen: the note on screen shows the same words. */
  .unseen {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .status {
    min-height: 1.4em;
    margin: 0.25rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
    text-align: center;
  }

  .sheet {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.625rem 1rem 1.375rem;
  }

  .sheet-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    max-width: 44rem;
    margin-bottom: 0.75rem;
  }

  .sheet-head h2 {
    margin: 0;
    font-size: 1.125rem;
  }

  .saving {
    margin: 0;
    color: var(--muted);
    font-size: 0.875rem;
    text-align: center;
  }

  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }

  .stage :global(.fly) {
    z-index: 4;
  }

  @media (min-width: 760px) {
    .top {
      min-height: 4.125rem;
      padding: 0 1.5rem;
    }

    .stage {
      flex: 0 0 auto;
      width: min(42.5rem, 100% - 3rem);
      min-height: 18.75rem;
      margin: 0 auto;
      padding: 1rem 0 0;
    }

    .acts {
      width: min(42.5rem, 100% - 3rem);
      margin: 0 auto;
      padding: 1.25rem 0;
    }
  }

  /* Kept, not removed, while the editor is open: the card on screen stays as it was. */
  .away {
    display: none;
  }
</style>
