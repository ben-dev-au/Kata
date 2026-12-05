<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { applyScheme, saveScheme, savedScheme, type Scheme } from "../styles/scheme";
  import { useApp } from "../nav/context";
  import PageHead from "./PageHead.svelte";

  const CHOICES: readonly [Scheme, string][] = [
    ["system", "Match system"],
    ["light", "Light"],
    ["dark", "Dark"],
  ];

  const { motion } = useApp();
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
