<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Match: prompts on the left, their answers shuffled on the right. Pick
     one of each: a right pair settles and fades; a wrong pair shakes once,
     and both prompts will count Again. Tab between tiles; Space or Enter
     picks. -->
<script lang="ts">
  import { onMount, tick } from "svelte";
  import CardHtml from "../card/CardHtml.svelte";
  import type { StudyPrompt } from "../core/api";
  import { hash, seeded } from "../home/seeded";

  interface Props {
    /** The board's prompts, fixed for its life. */
    prompts: readonly StudyPrompt[];
    reduced: boolean;
    /** A prompt matched; `right` when it was never part of a wrong pair. */
    onmatch: (prompt: StudyPrompt, right: boolean) => void;
    /** Every pair matched. */
    ondone: () => void;
  }

  const { prompts, reduced, onmatch, ondone }: Props = $props();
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
  /** What the last pick did, for everyone: motion is never the only sign. */
  let said = $state("");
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
      said = "Not a pair. Both come back later.";
      shake([questionTiles[q], answerTiles[a]]);
      return;
    }
    doneQuestions[q] = true;
    doneAnswers[a] = true;
    said = `A pair. ${String(doneQuestions.filter((done) => !done).length)} left on this board.`;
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
        <CardHtml html={prompt.view.frontHtml} />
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
  <p class="status" role="status" data-match-status>{said}</p>
</div>

<style>
  .board {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.625rem;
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

  .tile :global(.card-html) {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    pointer-events: none;
  }

  .tile :global(.card-html p) {
    margin: 0;
  }

  .tile[aria-pressed="true"] {
    box-shadow: inset 0 0 0 2px var(--ink);
  }

  .tile[data-wrong] {
    box-shadow: inset 0 0 0 2px var(--danger);
  }

  .status {
    grid-column: 1 / -1;
    min-height: 1.4em;
    margin: 0.25rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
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
