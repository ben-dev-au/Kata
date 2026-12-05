<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { applyScheme, saveScheme, savedScheme, type Scheme } from "../styles/scheme";
  import PageHead from "./PageHead.svelte";

  const CHOICES: readonly [Scheme, string][] = [
    ["system", "Match system"],
    ["light", "Light"],
    ["dark", "Dark"],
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

<style>
  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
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
