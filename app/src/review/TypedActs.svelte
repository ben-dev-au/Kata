<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Typed answer: type it, then check. Wrong with retry on, have another
     go (or show the answer); otherwise the verdict, the answer, and
     Continue. Only right first time counts as Good. -->
<script lang="ts">
  import { tick, untrack } from "svelte";
  import { CoreError, MAX_TYPED, type StudyPrompt, type TypedVerdict } from "../core/api";

  interface Props {
    /** The card these controls were made for; every callback names it, so a late one can be told apart. */
    card: StudyPrompt;
    retry: boolean;
    /** Check `given` against the prompt's answer. */
    check: (given: string) => Promise<TypedVerdict>;
    /** Show the card's answer. */
    onreveal: (card: StudyPrompt) => void;
    oncontinue: (rightFirstTry: boolean, card: StudyPrompt) => void;
    /** Set the card aside ungraded: deleted, or changed so it can't be typed. */
    ondrop: (card: StudyPrompt) => void;
  }

  const { card, retry, check, onreveal, oncontinue, ondrop }: Props = $props();
  /** Kept as it was when made: the card on screen may change before these controls go. */
  const asked = untrack(() => card);

  let value = $state("");
  /** Wrong answers so far. */
  let misses = $state(0);
  let checking = $state(false);
  let failed = $state(false);
  /** Once answered: right or not, and what was typed. */
  let answered = $state<{ right: boolean; given: string } | null>(null);
  /** Changed since it was shown, so it can't be typed: shown, then set aside ungraded. */
  let changed = $state(false);
  let field: HTMLInputElement | undefined = $state();
  let next: HTMLButtonElement | undefined = $state();

  const words = $derived.by(() => {
    if (changed) {
      return "This card changed since it was shown, so it isn’t graded.";
    }
    if (answered === null) {
      return misses > 0 ? "Not quite. Have another go." : "";
    }
    if (answered.right) {
      return misses === 0 ? "Correct" : `Correct on try ${String(misses + 1)}. It comes back later this session.`;
    }
    return answered.given === "" ? "Here’s the answer." : `Not quite. You typed “${answered.given}”.`;
  });

  function settle(right: boolean, given: string) {
    answered = { right, given };
    onreveal(asked);
    void tick().then(() => next?.focus({ preventScroll: true }));
  }

  /** Set once this card's controls are gone: a check that comes back later changes nothing. */
  let over = false;
  $effect(() => () => {
    over = true;
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const given = value.trim();
    if (given === "" || checking || answered !== null) {
      field?.focus();
      return;
    }
    checking = true;
    failed = false;
    try {
      const verdict = await check(given);
      if (over) {
        return;
      }
      if (!verdict.right && retry) {
        misses += 1;
        await tick();
        field?.focus({ preventScroll: true });
        field?.select();
      } else {
        settle(verdict.right, given);
      }
    } catch (error) {
      if (over) {
        return;
      }
      const kind = error instanceof CoreError ? error.detail.kind : null;
      if (kind === "gone") {
        // Deleted since it was shown: set aside, never graded.
        ondrop(asked);
      } else if (kind === "badInput") {
        // Edited since it was shown, to an answer too long to type: not the
        // person's miss, so shown and set aside ungraded.
        changed = true;
        settle(false, "");
      } else {
        failed = true;
      }
    } finally {
      checking = false;
    }
  }

  function giveUp() {
    if (answered === null) {
      settle(false, "");
    }
  }

  function go() {
    if (changed) {
      ondrop(asked);
    } else if (answered !== null) {
      oncontinue(answered.right && misses === 0, asked);
    }
  }

</script>

{#if words !== ""}
  <p class="verdict" class:right={answered?.right} role="status">
    {#if answered?.right}
      <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M4 10.5l4 4 8-9" /></svg>
    {:else}
      <svg viewBox="0 0 20 20" aria-hidden="true"><path d="M5.5 5.5l9 9M14.5 5.5l-9 9" /></svg>
    {/if}
    <span data-verdict>{words}</span>
  </p>
{/if}
{#if answered === null}
  <form class="typed" onsubmit={submit}>
    <input
      bind:this={field}
      bind:value
      aria-label="Your answer"
      placeholder="Type your answer"
      maxlength={MAX_TYPED}
      autocomplete="off"
      autocapitalize="off"
      autocorrect="off"
      spellcheck="false"
      enterkeyhint="done"
    />
    <button class="btn primary" type="submit" disabled={checking}>Check<kbd>Enter</kbd></button>
  </form>
  {#if failed}<p class="failed" role="alert">That answer couldn't be checked. Try again.</p>{/if}
  {#if misses > 0}<button class="btn full" data-giveup onclick={giveUp}>Show answer</button>{/if}
{:else}
  <button class="btn primary full" data-continue bind:this={next} onclick={go}>Continue<kbd>Enter</kbd></button>
{/if}

<style>
  .verdict {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    min-height: 1.5rem;
    margin: 0;
    font-size: 0.9375rem;
    overflow-wrap: anywhere;
  }

  .verdict.right {
    color: var(--done);
    font-weight: 600;
  }

  svg {
    flex: none;
    width: 1.125rem;
    height: 1.125rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 2.2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .typed {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0.5rem;
  }

  input {
    height: 3.375rem;
    padding: 0 1.25rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow:
      var(--shadow),
      inset 0 0 0 1.5px var(--line);
    color: var(--ink);
    font-family: var(--font-mono);
    font-size: 1rem;
    outline: none;
  }

  input:focus {
    box-shadow:
      var(--shadow),
      inset 0 0 0 2px var(--ink);
  }

  .failed {
    margin: 0;
    color: var(--muted);
    font-size: 0.875rem;
    text-align: center;
  }

</style>
