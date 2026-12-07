<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { applyScheme, saveScheme, savedScheme, type Scheme } from "../styles/scheme";
  import type { StudyMode } from "../core/api";
  import { useApp } from "../nav/context";
  import { WIDTHS } from "../editor/settings.svelte";
  import { CARD_CHOICES } from "../review/settings.svelte";
  import PageHead from "./PageHead.svelte";

  const CHOICES: readonly [Scheme, string][] = [
    ["system", "Match system"],
    ["light", "Light"],
    ["dark", "Dark"],
  ];

  const { motion, study, editor } = useApp();

  /** The Markdown markers each button and shortcut can insert; every one renders the same. */
  const STYLES = [
    ["bold", "Bold", ["**", "__"]],
    ["italic", "Italic", ["*", "_"]],
    ["bullet", "List bullet", ["-", "*", "+"]],
  ] as const;

  /** Each mode as "Cards per session" names it. */
  const MODES: readonly [StudyMode, string][] = [
    ["flip", "Review due"],
    ["typed", "Typed answer"],
    ["multiple_choice", "Multiple choice"],
    ["match", "Match"],
    ["cram", "Cram"],
  ];
  let scheme = $state<Scheme>(savedScheme());

  function choose(next: Scheme) {
    scheme = next;
    applyScheme(next);
    saveScheme(next);
  }
</script>

<PageHead title="You" />
<section aria-labelledby="appearance">
  <h2 id="appearance" class="section">Appearance</h2>
  <div class="choices" role="group" aria-labelledby="appearance">
    {#each CHOICES as [value, label] (value)}
      <button aria-pressed={scheme === value} data-scheme-choice={value} onclick={() => choose(value)}>{label}</button>
    {/each}
  </div>
</section>
<section aria-labelledby="study">
  <h2 id="study" class="section">Study</h2>
  <p class="label" id="grading">Grading buttons</p>
  <div class="choices" role="group" aria-labelledby="grading">
    {#each [[2, "Two"], [4, "Four"]] as const as [count, label] (count)}
      <button aria-pressed={study.buttons === count} onclick={() => (study.buttons = count)}>{label}</button>
    {/each}
  </div>
  <p class="note">Again and Good, or Again, Hard, Good and Easy.</p>
  <p class="label" id="per-session">Cards per session</p>
  <div class="modes" aria-labelledby="per-session" role="group">
    {#each MODES as [mode, name] (mode)}
      <div class="mode">
        <span id="cards-{mode}">{name}</span>
        <div class="choices" role="group" aria-label={name}>
          {#each CARD_CHOICES as count (count)}
            <button aria-pressed={study.cards[mode] === count} onclick={() => study.setCards(mode, count)}>{count === null ? "All" : count}</button>
          {/each}
        </div>
      </div>
    {/each}
  </div>
  <p class="label">Typed answers</p>
  <div class="toggles">
    <button class="toggle" aria-pressed={study.accents === "count"} data-accents onclick={() => (study.accents = study.accents === "count" ? "ignore" : "count")}>Accents count</button>
    <button class="toggle" aria-pressed={study.retry} data-retry onclick={() => (study.retry = !study.retry)}>Retry a wrong typed answer</button>
  </div>
</section>
<section aria-labelledby="editor">
  <h2 id="editor" class="section">Editor</h2>
  <button class="toggle" aria-pressed={editor.source} data-source-mode onclick={() => (editor.source = !editor.source)}>Source mode</button>
  <p class="note">Shows every Markdown mark as typed, instead of hiding them away from the cursor.</p>
  <p class="label" id="markers">Markdown the buttons write</p>
  <div class="modes" aria-labelledby="markers" role="group">
    {#each STYLES as [part, name, markers] (part)}
      <div class="mode">
        <span>{name}</span>
        <div class="choices" role="group" aria-label={name}>
          {#each markers as marker (marker)}
            <button class="marker" aria-pressed={editor.style[part] === marker} onclick={() => editor.setStyle(part, marker)}>{marker}</button>
          {/each}
        </div>
      </div>
    {/each}
  </div>
  <p class="label" id="width">Format code to fit</p>
  <div class="choices" role="group" aria-labelledby="width">
    {#each WIDTHS as width (width)}
      <button class="marker" aria-pressed={editor.width === width} onclick={() => (editor.width = width)}>{width}</button>
    {/each}
  </div>
  <p class="note">Characters a line. 60 fits a phone without scrolling sideways.</p>
</section>
<section aria-labelledby="motion">
  <h2 id="motion" class="section">Motion</h2>
  <button class="toggle" aria-pressed={motion.own} data-reduce-motion onclick={() => (motion.own = !motion.own)}>Reduce motion</button>
  <p class="note">Also on whenever this device asks for less motion.</p>
</section>

<style>
  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .label {
    margin: 1rem 0 0.375rem;
    font-size: 0.875rem;
    font-weight: 600;
  }

  .label:first-of-type {
    margin-top: 0;
  }

  .modes {
    display: grid;
    gap: 0.375rem;
  }

  .mode {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.25rem 0.75rem;
    max-width: 30rem;
    font-size: 0.875rem;
  }

  .toggles {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  section + section {
    margin-top: 1.5rem;
  }

  .note {
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .toggle {
    background: var(--sunk);
  }

  .marker {
    min-width: 2.75rem;
    font-family: var(--font-mono);
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    padding: 0.25rem;
    border-radius: 999px;
    background: var(--sunk);
    width: fit-content;
    max-width: 100%;
  }

  button {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
  }

  button[aria-pressed="true"] {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
  }
</style>
