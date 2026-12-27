<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Match: prompts on the left, their answers shuffled on the right. Pick
     one of each: a right pair settles and fades; a wrong pair shakes once,
     and both prompts will count Again. Tab between tiles; Space or Enter
     picks. -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import { askedCloze } from "../card/ask";
  import CardHtml from "../card/CardHtml.svelte";
  import type { StudyPrompt } from "../core/api";
  import { hash, seeded } from "../home/seeded";

  interface Props {
    /** The board's prompts, fixed for its life. */
    prompts: readonly StudyPrompt[];
    reduced: boolean;
    /** A prompt matched; `right` when it was never part of a wrong pair. */
    onmatch: (prompt: StudyPrompt, right: boolean) => void;
    /** Say what a pick did, for those who can't see it. */
    onsay: (words: string) => void;
    /** Every pair matched. */
    ondone: () => void;
  }

  const { prompts, reduced, onmatch, onsay, ondone }: Props = $props();
  // Review draws a new board for new prompts, so these stay as they began.
  // svelte-ignore state_referenced_locally
  const pairs = prompts;

  /** The answers' order on the right, fixed by the board's prompts. */
  const order = (() => {
    const random = seeded(hash(pairs.map((p) => `${p.view.prompt.card}/${p.view.prompt.key}`).join(" ")));
    const at = pairs.map((_, i) => ({ i, sort: random() }));
    return at.sort((a, b) => a.sort - b.sort).map((x) => x.i);
  })();
  const answerOf = (i: number) => pairs[i]?.answer ?? "";

  let question = $state<number | null>(null);
  let answer = $state<number | null>(null);
  const doneQuestions = $state(pairs.map(() => false));
  const doneAnswers = $state(pairs.map(() => false));
  /** The tiles of the last wrong pair, marked until the next pick. */
  let wrongQuestion = $state<number | null>(null);
  let wrongAnswer = $state<number | null>(null);
  /** Prompts that were part of a wrong pair. */
  const missed = pairs.map(() => false);
  const questionTiles: HTMLButtonElement[] = [];
  const answerTiles: HTMLButtonElement[] = [];

  function shake(tiles: (HTMLButtonElement | undefined)[]) {
    if (reduced) {
      return;
    }
    for (const tile of tiles) {
      tile?.animate(
        [{ transform: "none" }, { transform: "translateX(-6px)" }, { transform: "translateX(5px)" }, { transform: "translateX(-3px)" }, { transform: "none" }],
        { duration: 200, easing: "ease-out" },
      );
    }
  }

  async function settle() {
    const q = question;
    const a = answer;
    if (q === null || a === null) {
      return;
    }
    question = null;
    answer = null;
    const prompt = pairs[q];
    const owner = order[a];
    if (!prompt || owner === undefined) {
      return;
    }
    if (answerOf(q) !== answerOf(owner)) {
      missed[q] = true;
      missed[owner] = true;
      wrongQuestion = q;
      wrongAnswer = a;
      onsay("Not a pair. Both come back later.");
      shake([questionTiles[q], answerTiles[a]]);
      return;
    }
    doneQuestions[q] = true;
    doneAnswers[a] = true;
    const left = doneQuestions.filter((done) => !done).length;
    onsay(left === 0 ? "A pair. That board is done." : `A pair. ${String(left)} left on this board.`);
    onmatch(prompt, !missed[q]);
    if (doneQuestions.every(Boolean)) {
      ondone();
      return;
    }
    // The matched tiles can't be focused now: on to the next prompt left.
    await tick();
    const next = questionTiles.find((tile, i) => !doneQuestions[i] && tile.isConnected);
    if (document.activeElement === document.body || document.activeElement === null) {
      next?.focus({ preventScroll: true });
    }
  }

  // Each board starts with its first prompt ready for the keyboard.
  onMount(() => {
    questionTiles[0]?.focus({ preventScroll: true });
  });

  function pickQuestion(i: number) {
    wrongQuestion = null;
    wrongAnswer = null;
    question = question === i ? null : i;
    void settle();
  }

  function pickAnswer(i: number) {
    wrongQuestion = null;
    wrongAnswer = null;
    answer = answer === i ? null : i;
    void settle();
  }
</script>

<div class="board" class:still={reduced} data-match-board>
  <div class="column" role="group" aria-label="Prompts">
    {#each pairs as prompt, i (i)}
      {@const asked = askedCloze(prompt.view.prompt.key)}
      <button
        class="tile"
        data-tile="question"
        data-matched={doneQuestions[i] ? "" : undefined}
        data-wrong={wrongQuestion === i ? "" : undefined}
        aria-pressed={question === i}
        disabled={doneQuestions[i]}
        bind:this={questionTiles[i]}
        onclick={() => pickQuestion(i)}
      >
        <CardHtml html={prompt.view.frontHtml} ask={asked === null ? null : { cloze: asked, shown: false }} plain />
      </button>
    {/each}
  </div>
  <div class="column" role="group" aria-label="Answers">
    {#each order as owner, i (i)}
      <button
        class="tile"
        data-tile="answer"
        data-matched={doneAnswers[i] ? "" : undefined}
        data-wrong={wrongAnswer === i ? "" : undefined}
        aria-pressed={answer === i}
        disabled={doneAnswers[i]}
        bind:this={answerTiles[i]}
        onclick={() => pickAnswer(i)}
        dir="auto">{answerOf(owner)}</button
      >
    {/each}
  </div>
</div>

<style>
  /* Tiles grow to show their whole prompt, so a board taller than the
     stage scrolls (the stage lets it shrink). The padding keeps tile
     shadows and the shake inside it; a wide line is cut in its tile, never
     scrolled sideways. */
  .board {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 0.625rem;
    flex: 0 1 auto;
    min-height: 0;
    overflow: hidden auto;
    padding: 0.5rem;
    margin: -0.5rem;
  }

  .column {
    display: grid;
    align-content: start;
    gap: 0.5rem;
  }

  .tile {
    display: block;
    min-height: 3.25rem;
    padding: 0.625rem 0.875rem;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
    line-height: 1.35;
    text-align: start;
    overflow: hidden;
    overflow-wrap: anywhere;
    cursor: pointer;
    transition:
      opacity 200ms,
      box-shadow 120ms;
  }

  /* The whole prompt shows, however long: the tile grows to hold it. */
  .tile :global(.card-html) {
    pointer-events: none;
  }

  .tile :global(.card-html p) {
    margin: 0;
  }

  /* A tile can't be scrolled, so code wraps in it rather than running past
     its edge. */
  .tile :global(.card-html pre) {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .tile[aria-pressed="true"] {
    box-shadow: inset 0 0 0 2px var(--ink);
  }

  .tile[data-wrong] {
    box-shadow: inset 0 0 0 2px var(--danger);
  }

  .tile[data-matched] {
    opacity: 0;
    cursor: default;
  }

  .still .tile {
    transition: none;
  }

  @media (min-width: 760px) {
    .tile {
      min-height: 3.75rem;
      font-size: 1rem;
    }
  }
</style>
