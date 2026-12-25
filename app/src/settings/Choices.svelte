<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A group of choices, each a button: one on at a time, or any mix. They
     share their lines evenly, so a group that wraps keeps its shape. -->
<script lang="ts" generics="T extends string | number | null">
  import type { HTMLAttributes } from "svelte/elements";

  interface Props extends Omit<HTMLAttributes<HTMLDivElement>, "onchoose"> {
    /** Each choice: its value, its words, and what it's called where those are short ("Mon", "Monday"). */
    choices: readonly (readonly [T, string, string?])[];
    isOn: (value: T) => boolean;
    onchoose: (value: T) => void;
    /** Marks typed as they are: Markdown and numbers of characters. */
    mono?: boolean;
  }

  const { choices, isOn, onchoose, mono = false, ...rest }: Props = $props();
</script>

<div class="choices" class:mono role="group" {...rest}>
  {#each choices as [value, words, full] (value)}
    <button type="button" aria-label={full} aria-pressed={isOn(value)} data-choice={value ?? "none"} onclick={() => onchoose(value)}>{words}</button>
  {/each}
</div>

<style>
  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 0.125rem;
    max-width: 100%;
    padding: 0.1875rem;
    border-radius: 1.25rem;
    background: var(--sunk);
  }

  button {
    flex: 1 0 auto;
    min-height: 2.25rem;
    max-width: 100%;
    padding: 0 0.75rem;
    border: 0;
    border-radius: 1.125rem;
    background: none;
    color: var(--muted);
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }

  .mono button {
    min-width: 2.75rem;
    font-family: var(--font-mono);
  }

  button[aria-pressed="true"] {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
  }

  /* Narrow enough that a week, or eight choices, stay on one line of a phone. */
  :global(.app:not(.wide)) button {
    padding: 0 0.5rem;
  }
</style>
