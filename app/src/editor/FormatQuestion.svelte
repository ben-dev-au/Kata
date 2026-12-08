<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Asks before a formatter downloads; focus goes to the question. -->
<script lang="ts">
  import type { Question } from "./formatters/question.svelte";

  const { question }: { question: Question } = $props();
  let yes = $state<HTMLButtonElement>();

  $effect(() => {
    if (question.text) {
      yes?.focus();
    }
  });
</script>

{#if question.text}
  <div class="question" role="group" aria-label="Download a formatter" data-format-question>
    <p>{question.text}</p>
    <button type="button" bind:this={yes} onclick={() => question.answer(true)}>Download</button>
    <button type="button" onclick={() => question.answer(false)}>Not now</button>
  </div>
{/if}

<style>
  .question {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  .question p {
    margin: 0;
    flex-basis: 100%;
  }
</style>
