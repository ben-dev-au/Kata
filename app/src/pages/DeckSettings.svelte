<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A deck's settings: its name, its collection (decision 43), the
     language its new code blocks start in, and its course: learn-by dates
     and whether its cards are nice to learn (decisions 82 and 83). -->
<script module lang="ts">
  import { SvelteMap } from "svelte/reactivity";

  /**
   * The moves asked for, from every settings page, saved one after another
   * so the last one chosen lands last: a page that closes sends its choice
   * as it goes, and the next page's must wait for it.
   */
  let moves = Promise.resolve();

  /** Course saves from every settings page, one after another, so the last one chosen lands last. */
  let courseSaves = Promise.resolve();

  /**
   * Each deck's course as chosen and not yet read back, kept past its page:
   * a page opened meanwhile shows it and builds on it. Each choice is its
   * own object, so a save clears only its own choice, never a later one
   * that happens to be equal.
   */
  const chosenCourse = new SvelteMap<string, { dates: { value: string[] } | undefined; nice: { value: boolean } | undefined }>();

  /** For tests: start afresh, so a save one test left waiting never holds up or shows in the next. */
  export function forgetCourseSaves(): void {
    courseSaves = Promise.resolve();
    chosenCourse.clear();
  }
</script>

<script lang="ts">
  import { onDestroy } from "svelte";
  import { isGone } from "../core/api";
  import { LANGUAGE_CHOICES } from "../editor/code-blocks";
  import NameDialog from "../names/NameDialog.svelte";
  import type { Params } from "../nav/router.svelte";
  import { useApp } from "../nav/context";
  import { longDate } from "../settings/time";
  import Setting from "../settings/Setting.svelte";
  import Switch from "../settings/Switch.svelte";
  import PageHead from "./PageHead.svelte";

  const { params }: { params: Params } = $props();
  const { library, home } = useApp();
  const id = (() => params["id"] ?? "")();
  const deck = $derived(library.deck(id));
  let renaming = $state(false);
  let renameButton = $state<HTMLButtonElement>();
  let problem = $state("");
  /** Bumped when a move fails, to draw the choices again from what is saved. */
  let attempt = $state(0);

  let languageProblem = $state("");

  async function setLanguage(language: string) {
    languageProblem = "";
    try {
      await library.core.setDeckLanguage(id, language);
    } catch (error) {
      if (isGone(error)) {
        // The deck was deleted elsewhere: read again, and the page shows it
        // gone; if that read fails, say so here.
        await library.settle();
        if (library.deck(id)) {
          languageProblem = DECK_GONE;
          attempt += 1;
        }
        return;
      }
      languageProblem = "Kata couldn't change the language. Try again.";
      attempt += 1;
      return;
    }
    await library.settle();
  }

  const DECK_GONE = "This deck has been deleted, perhaps on another device.";

  // The course as chosen and not yet read back, so a save landing meanwhile doesn't flick it back.
  const course = $derived(chosenCourse.get(id));
  const dates = $derived(course?.dates?.value ?? deck?.assessments ?? []);
  const nice = $derived(course?.nice?.value ?? deck?.nice ?? false);
  let newDate = $state("");
  let courseProblem = $state("");

  function saveCourse(change: { assessments?: string[]; nice?: boolean }) {
    courseProblem = "";
    const mine = {
      dates: change.assessments ? { value: change.assessments } : undefined,
      nice: change.nice === undefined ? undefined : { value: change.nice },
    };
    const before = chosenCourse.get(id);
    chosenCourse.set(id, { dates: mine.dates ?? before?.dates, nice: mine.nice ?? before?.nice });
    courseSaves = courseSaves.then(async () => {
      try {
        await library.core.setDeckCourse(id, change);
      } catch (error) {
        courseProblem = isGone(error) ? DECK_GONE : "Kata couldn't save that. Try again.";
      }
      await library.settle();
      // Shown from the library once the last choice has been read back.
      const now = chosenCourse.get(id);
      const left = { dates: now?.dates === mine.dates ? undefined : now?.dates, nice: now?.nice === mine.nice ? undefined : now?.nice };
      if (left.dates || left.nice) {
        chosenCourse.set(id, left);
      } else {
        chosenCourse.delete(id);
      }
    });
  }

  function addDate() {
    if (newDate === "") {
      courseProblem = "Choose a date first.";
      return;
    }
    saveCourse({ assessments: [...new Set([...dates, newDate])].sort() });
    newDate = "";
  }

  /**
   * What a move that found something deleted says, after reading again. A
   * deck shown as gone needs no words; a move to no collection can only
   * find the deck gone; and after a failed read, either may be.
   */
  function goneSays(collection: string | null): string {
    if (!library.deck(id)) {
      return "";
    }
    if (collection === null) {
      return DECK_GONE;
    }
    return library.unread
      ? "This deck or that collection has been deleted, perhaps on another device."
      : "That collection has been deleted, perhaps on another device.";
  }

  async function rename(name: string) {
    await library.core.renameDeck(id, name);
    await library.settle();
  }

  /** How long a choice must stay before the deck moves: arrow keys pass through each choice on the way. */
  const SETTLE_MS = 600;
  /** The collection chosen and not yet asked for, if any. */
  let chosen: { collection: string | null } | null = null;
  let settle: ReturnType<typeof setTimeout> | undefined;
  /**
   * The last choice, shown until its move lands, so an earlier move landing
   * meanwhile doesn't flick the radios back.
   */
  let shown = $state<{ collection: string | null } | null>(null);
  /** Where the deck is: as the library had it before the first of the choices not yet landed, then where each move put it. */
  let at: string | null = null;
  /** A move landed and the read after it failed: until a read lands, `at` is newer than the library. */
  let ahead = $state(false);
  $effect(() => {
    if (!library.unread) ahead = false;
  });
  /** Whether any of those choices moved it. */
  let moved = false;
  const showing = $derived(shown ? shown.collection : (deck?.collection ?? null));

  function choose(collection: string | null) {
    if (shown === null) {
      if (!ahead) at = deck?.collection ?? null;
      moved = false;
    }
    chosen = { collection };
    shown = chosen;
    clearTimeout(settle);
    settle = setTimeout(settled, SETTLE_MS);
  }

  /** Ask for the last choice now: it has stayed, focus has left the choices, or the page is closing. */
  function settled() {
    clearTimeout(settle);
    if (chosen) {
      const { collection } = chosen;
      chosen = null;
      move(collection);
    }
  }

  onDestroy(settled);

  // A phone closes an app from the background: a choice can't wait then.
  function hidden() {
    if (document.visibilityState === "hidden") {
      settled();
    }
  }

  function leaving(event: FocusEvent) {
    const into = event.relatedTarget;
    if (!(into instanceof Node && (event.currentTarget as HTMLElement).contains(into))) {
      settled();
    }
  }

  /** A language chosen waits behind the saves before it, so the last one chosen lands last. */
  function chooseLanguage(language: string) {
    moves = moves.then(() => setLanguage(language));
  }

  function move(collection: string | null) {
    const asked = shown;
    moves = moves.then(async () => {
      await moveNow(collection);
      // Landed or refused: from now the library says where the deck is,
      // unless another choice came meanwhile.
      if (shown === asked) {
        shown = null;
        // Home shows it where it ended, as Move to does. Not asked of the library: the read after a move can fail.
        if (moved) home.reveal([], id, at ?? "none");
      }
    });
  }

  async function moveNow(collection: string | null) {
    problem = "";
    try {
      await library.core.moveDeck(id, null, collection);
    } catch (error) {
      if (isGone(error)) {
        // The deck or that collection was deleted elsewhere: read again, so
        // a deleted deck shows as gone and a deleted collection leaves the list.
        await library.settle();
        problem = goneSays(collection);
        attempt += 1;
        return;
      }
      problem = "Kata couldn't move the deck. Try again.";
      attempt += 1;
      return;
    }
    moved ||= collection !== at;
    at = collection;
    await library.settle();
    ahead = library.unread;
  }
</script>

<svelte:document onvisibilitychange={hidden} />

{#if deck}
  <PageHead title="Deck settings" back />
  <section aria-labelledby="name-{id}">
    <h2 class="head" id="name-{id}">Name</h2>
    <div class="panel name">
      <span data-settings-name dir="auto">{deck.name}</span>
      <button class="btn" bind:this={renameButton} onclick={() => (renaming = true)}>Rename</button>
    </div>
  </section>
  {#if deck.parent !== null}
    <!-- A deck inside another is in its top deck's collection (decision 116): Move to moves it. -->
    <section aria-labelledby="collection-{id}">
      <h2 class="head" id="collection-{id}">Collection</h2>
      <p class="panel note" data-collection-from>Inside {library.deck(deck.parent)?.name ?? "another deck"}, so it's in that deck's collection. Use Move to on the deck to move it.</p>
    </section>
  {:else}
  <fieldset class="collections" onfocusout={leaving}>
    <legend class="head">Collection</legend>
    {#key attempt}<div class="panel">
      {#each library.collections as c (c.id)}
        <label class="pick"><input type="radio" name="collection-{id}" checked={showing === c.id} onchange={() => choose(c.id)} /><span dir="auto">{c.name}</span></label>
      {/each}
      <label class="pick"><input type="radio" name="collection-{id}" checked={showing === null} onchange={() => choose(null)} /><span>No collection</span></label>
    </div>{/key}
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
  </fieldset>
  {/if}
  <section aria-labelledby="code-{id}">
    <h2 class="head" id="code-{id}">Code</h2>
    {#key attempt}<label class="panel name language"
        ><span>New code blocks</span>
        <select value={deck.codeLanguage} onchange={(e) => chooseLanguage(e.currentTarget.value)}>
          {#each LANGUAGE_CHOICES as choice (choice.id)}<option value={choice.id}>{choice.name}</option>{/each}
        </select></label
      >{/key}
    {#if languageProblem}<p class="problem" role="alert">{languageProblem}</p>{/if}
  </section>
  <section data-course aria-labelledby="course-{id}">
    <h2 class="head" id="course-{id}">Course</h2>
    <div class="panel course">
      <p class="label" id="dates-{id}">Learn-by dates</p>
      {#if dates.length > 0}
        <ul class="dates" aria-labelledby="dates-{id}">
          {#each dates as date (date)}
            <li data-assessment>
              <span>Learn by {longDate(date)}</span>
              <button class="btn small" aria-label="Remove {longDate(date)}" onclick={() => saveCourse({ assessments: dates.filter((d) => d !== date) })}>Remove</button>
            </li>
          {/each}
        </ul>
      {/if}
      <form
        class="add-date"
        onsubmit={(e) => {
          e.preventDefault();
          addDate();
        }}
      >
        <label>Learn by <input type="date" bind:value={newDate} /></label>
        <button class="btn small" type="submit">Add date</button>
      </form>
    </div>
    <div class="panel nice">
      <Setting name="Nice to learn" note="Cards in this deck can wait when your day is full.">
        {#snippet children(named)}<Switch {...named} on={nice} onswitch={(on) => saveCourse({ nice: on })} />{/snippet}
      </Setting>
    </div>
    {#if courseProblem}<p class="problem" role="alert">{courseProblem}</p>{/if}
  </section>
  {#if renaming}
    <NameDialog
      title="Rename deck"
      action="Rename"
      name={deck.name}
      save={rename}
      onclose={() => {
        renaming = false;
        renameButton?.focus();
        // Read again in case the deck went while the dialog was open.
        void library.settle();
      }}
    />
  {/if}
{:else}
  <PageHead title="Deck not found" sub="It may have been deleted on another device." back />
{/if}

<style>
  .head {
    display: block;
    width: 100%;
    margin: var(--space-part) 0 var(--space-head);
    padding: 0 0 0.5rem;
    box-shadow: inset 0 -1px 0 var(--rule);
    font-size: 1.0625rem;
    font-weight: 700;
  }

  .panel {
    display: grid;
    padding: 0.25rem 0.875rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .language select {
    min-height: 2.25rem;
    padding: 0 0.625rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    font: inherit;
  }

  .name {
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.75rem;
    min-height: 3.5rem;
  }

  .name span {
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  .btn {
    min-height: 2.75rem;
    padding: 0 1.125rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    font-size: 0.9375rem;
    cursor: pointer;
  }

  /* The space above is the fieldset's: only some engines give a legend its own. */
  fieldset {
    min-width: 0;
    margin: var(--space-part) 0 0;
    padding: 0;
    border: 0;
  }

  legend.head {
    margin-top: 0;
  }

  .pick {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.75rem;
    min-width: 0;
  }

  .pick span {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .pick input {
    flex: none;
    width: 1.125rem;
    height: 1.125rem;
    margin: 0;
    accent-color: var(--action);
  }

  .course {
    gap: 0.5rem;
    padding: 0.75rem 0.875rem;
  }

  .label {
    margin: 0;
    font-weight: 600;
  }

  .dates {
    display: grid;
    gap: 0.25rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .dates li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .add-date {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 0.5rem 0.75rem;
  }

  .add-date label {
    display: grid;
    gap: 0.25rem;
    color: var(--muted);
    font-size: 0.875rem;
    font-weight: 600;
  }

  .add-date input {
    min-height: 2.25rem;
    padding: 0 0.5rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  .small {
    min-height: 2.25rem;
    padding: 0 0.875rem;
    font-size: 0.875rem;
  }

  .nice {
    margin-top: 0.5rem;
    padding: 0;
  }

  .note {
    margin: 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .problem {
    margin: 0.5rem 0 0;
    color: var(--danger);
    font-size: 0.875rem;
  }
</style>
