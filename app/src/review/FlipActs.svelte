<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Flip: "Show answer", then the grades. A drag past the line lights the
     grade it gives and says so, so colour is never the only signal. -->
<script lang="ts">
  import type { Grade } from "../core/api";
  import type { Buttons } from "./settings.svelte";

  interface Props {
    revealed: boolean;
    buttons: Buttons;
    /** The grade a drag would give if let go now. */
    lit: Grade | null;
    /** The drag's words: where it stands. */
    hint: string;
    onshow: () => void;
    ongrade: (grade: Grade) => void;
  }

  const { revealed, buttons, lit, hint, onshow, ongrade }: Props = $props();

  const GRADES: Readonly<Record<Buttons, readonly [Grade, string][]>> = {
    2: [
      ["again", "Again"],
      ["good", "Good"],
    ],
    4: [
      ["again", "Again"],
      ["hard", "Hard"],
      ["good", "Good"],
      ["easy", "Easy"],
    ],
  };
</script>

{#if revealed}
  <p class="hint" data-hint aria-live="polite">{hint}</p>
  <div class="grades" class:four={buttons === 4}>
    {#each GRADES[buttons] as [grade, label], i (grade)}
      <button class="btn full" data-grade={grade} data-lit={lit === grade ? "" : undefined} onclick={() => ongrade(grade)}>
        {label}<kbd>{i + 1}</kbd>
      </button>
    {/each}
  </div>
{:else}
  <button class="btn primary full" data-show onclick={onshow}>Show answer<kbd>Space</kbd></button>
{/if}

<style>
  .hint {
    min-height: 1.25rem;
    margin: 0;
    color: var(--muted);
    font-size: 0.84375rem;
    text-align: center;
  }

  .grades {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.625rem;
  }

  .grades.four {
    grid-template-columns: repeat(4, 1fr);
    gap: 0.5rem;
  }

  .grades .btn {
    transition:
      background 120ms,
      box-shadow 120ms;
  }

  .four .btn {
    padding: 0 0.5rem;
  }

  [data-lit][data-grade="good"] {
    background: color-mix(in srgb, var(--done) 16%, var(--surface));
    box-shadow: inset 0 0 0 2px var(--done);
  }

  [data-lit][data-grade="again"] {
    background: color-mix(in srgb, var(--danger) 16%, var(--surface));
    box-shadow: inset 0 0 0 2px var(--danger);
  }

  @media (min-width: 760px) {
    .hint {
      display: none;
    }
  }

  @media (max-width: 759px) {
    .four kbd {
      display: none;
    }
  }
</style>
