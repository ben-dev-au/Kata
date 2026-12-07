<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Multiple choice: four options, picked by tap or by 1 to 4. After a
     pick, the right one is ticked and a wrong pick crossed; then Continue. -->
<script lang="ts">
  import { tick } from "svelte";

  interface Props {
    /** The right answer and three wrong ones, in their order. Text, never HTML. */
    options: readonly string[];
    answer: string;
    onreveal: () => void;
    oncontinue: (right: boolean) => void;
  }

  const { options, answer, onreveal, oncontinue }: Props = $props();
  let picked = $state<number | null>(null);
  let next: HTMLButtonElement | undefined = $state();
  let list: HTMLDivElement | undefined = $state();

  function pick(at: number) {
    if (picked !== null || at < 0 || at >= options.length) {
      return;
    }
    picked = at;
    onreveal();
    void tick().then(() => next?.focus({ preventScroll: true }));
  }

  function go() {
    if (picked !== null) {
      oncontinue(options[picked] === answer);
    }
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.repeat || event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey) {
      return;
    }
    // Made inert (review is closing): the keys pick nothing, as clicks don't.
    if (list?.closest("[inert]")) {
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest("[role=menu], input, textarea")) {
      return;
    }
    if (picked === null && /^[1-9]$/.test(event.key)) {
      event.preventDefault();
      pick(Number(event.key) - 1);
    } else if (picked !== null && event.key === "Enter" && !target?.closest("button")) {
      event.preventDefault();
      go();
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="options" bind:this={list}>
  {#each options as option, i (i)}
    {@const right = picked !== null && option === answer}
    {@const wrong = picked === i && option !== answer}
    <button class="option" data-option data-right={right ? "" : undefined} data-wrong={wrong ? "" : undefined} disabled={picked !== null} onclick={() => pick(i)}>
      <kbd>{i + 1}</kbd><span dir="auto">{option}</span>
      {#if right}
        <svg viewBox="0 0 20 20" role="img" aria-label="Right"><path d="M4 10.5l4 4 8-9" /></svg>
      {:else if wrong}
        <svg viewBox="0 0 20 20" role="img" aria-label="Your pick"><path d="M5.5 5.5l9 9M14.5 5.5l-9 9" /></svg>
      {/if}
    </button>
  {/each}
</div>
<p class="result" role="status" data-choice-result>
  {#if picked !== null}{options[picked] === answer ? "Right." : `Not quite. The answer is “${answer}”.`}{/if}
</p>
{#if picked !== null}
  <button class="btn primary full" data-continue bind:this={next} onclick={go}>Continue<kbd>Enter</kbd></button>
{/if}

<style>
  /* Said, not shown: the options show it with a tick and a cross. */
  .result {
    position: absolute;
    width: 1px;
    height: 1px;
    margin: 0;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .options {
    display: grid;
    gap: 0.5rem;
  }

  .option {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 0.625rem;
    width: 100%;
    min-height: 3rem;
    padding: 0.5rem 1.125rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-size: 0.9375rem;
    text-align: start;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .option:disabled {
    cursor: default;
  }

  .option[data-right] {
    box-shadow: inset 0 0 0 2px var(--done);
  }

  .option[data-right] svg {
    color: var(--done);
  }

  .option[data-wrong] {
    box-shadow: inset 0 0 0 2px var(--ink);
    opacity: 0.8;
  }

  svg {
    width: 1.125rem;
    height: 1.125rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 2.2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  @media (min-width: 760px) {
    .options {
      grid-template-columns: 1fr 1fr;
    }
  }
</style>
