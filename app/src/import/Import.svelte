<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Import: choose or drop a file, or paste text; then its plan, the import
     and its summary. Files are read on this device. -->
<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { pageIfAny, useApp } from "../nav/context";
  import PageHead from "../pages/PageHead.svelte";
  import { DROP_POLL_MS, ImportFlow } from "./flow.svelte";
  import Plan from "./Plan.svelte";
  import Summary from "./Summary.svelte";
  import { ACCEPT, FORMATS, size } from "./words";

  const { library, router } = useApp();
  const page = pageIfAny();
  const flow = new ImportFlow(library.core, () => library.settle());
  // An import left writing when this screen last closed shows again.
  flow.resume();
  let pasting = $state(false);
  let pasted = $state("");
  const id = $props.id();
  const PASTE_EXAMPLE = "mitochondria\tmakes the cell's energy\nribosome\tbuilds proteins";

  // A file dropped on the window reaches the core, never the page: the
  // screen asks for it while it waits for one.
  let dropTimer: ReturnType<typeof setInterval> | null = null;
  onMount(() => {
    dropTimer = setInterval(() => {
      // An import left while it was still starting is carried once it answers.
      flow.resume();
      void flow.checkDropped();
    }, DROP_POLL_MS);
  });
  onDestroy(() => {
    if (dropTimer !== null) clearInterval(dropTimer);
    // An import running carries on; anything else is let go.
    void flow.leave();
  });

  function picked(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = "";
    if (file) void flow.chooseFile(file);
  }
</script>

<div class="page-head"><PageHead title="Import" {...(flow.plan !== null && (flow.stage === "plan" || flow.stage === "importing") ? {} : { sub: "Files are read on this device. Nothing is uploaded." })} back /></div>

<div class="import" data-import={flow.stage}>
  {#if flow.stage === "choose"}
    <section class="panel entry" aria-labelledby="{id}-in">
      <h2 id="{id}-in">Bring your cards in</h2>
      <p class="formats">From {FORMATS}. <span class="drop">Or drop a file on this window.</span></p>
      <div class="ways">
        <label class="btn go">
          Choose a file
          <input type="file" accept={ACCEPT} onchange={picked} data-choose-file />
        </label>
        <button type="button" class="btn" aria-expanded={pasting} onclick={() => (pasting = !pasting)} data-paste>Paste text</button>
      </div>
      {#if pasting}
        <div class="paste">
          <label for="{id}-text">One card on each line, with the front and back separated by a tab or a comma.</label>
          <textarea id="{id}-text" rows="5" spellcheck="false" bind:value={pasted} placeholder={PASTE_EXAMPLE} data-paste-text></textarea>
          <div class="acts">
            <button type="button" class="btn go" onclick={() => void flow.pasteText(pasted)} data-read-paste>Read it</button>
            <button type="button" class="link" onclick={() => (pasting = false)}>Cancel</button>
          </div>
        </div>
      {/if}
      {#if flow.problem}<p class="problem" role="alert" data-import-problem>{flow.problem}</p>{/if}
    </section>
  {:else if flow.stage === "reading"}
    <section class="panel" aria-live="polite" data-reading>
      <h2>Reading {flow.reading === "" ? "your text" : flow.reading}</h2>
      {#if flow.size > 0 && flow.reading !== ""}
        <div class="bar" role="progressbar" aria-label="Reading" aria-valuemin="0" aria-valuemax={flow.size} aria-valuenow={flow.sent}>
          <i style:transform="scaleX({flow.size === 0 ? 0 : flow.sent / flow.size})"></i>
        </div>
        <p class="note">{size(flow.sent)} of {size(flow.size)}</p>
      {:else}
        <p class="note">Reading…</p>
      {/if}
    </section>
  {:else if flow.stage === "done" && flow.summary === null}
    <section class="panel">
      <p class="problem" role="alert" data-import-problem>{flow.problem}</p>
      <div class="acts"><button type="button" class="btn" onclick={() => void flow.restart()}>Choose a file</button></div>
    </section>
  {:else if flow.stage === "done" && flow.summary}
    <Summary summary={flow.summary} plan={flow.plan} onopen={(id, opener) => router.open("home", "collection", { id }, opener)} onagain={() => void flow.restart()} ondone={() => void (page ? page.leave() : router.back())} />
  {:else if flow.plan}
    <Plan {flow} plan={flow.plan} />
  {/if}
</div>

<style>
  .import {
    display: grid;
    gap: 1rem;
    max-width: 52rem;
  }

  /* On a phone a card open to check has the screen to itself, with its own way back. */
  :global(.app:not(.wide)) .page-head:has(+ .import :global([data-card-open])) {
    display: none;
  }

  /* The table has columns to fit. */
  .import:has(:global([data-import-foot])) {
    max-width: 64rem;
  }

  .panel {
    padding: 1.125rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  h2 {
    margin: 0 0 0.375rem;
    font-size: 1.0625rem;
    font-weight: 700;
  }

  .formats,
  .note {
    margin: 0;
    color: var(--muted);
    line-height: 1.45;
  }

  /* A phone has no window to drop on. */
  @media (max-width: 759px) {
    .drop {
      display: none;
    }
  }

  .ways,
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 0.625rem;
    margin-top: 1rem;
  }

  .btn {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    padding: 0 1.125rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    cursor: pointer;
  }

  .go {
    background: var(--action);
    box-shadow: none;
    color: var(--action-ink);
  }

  /* The file input sits under its label, out of sight but still reachable. */
  label.btn {
    position: relative;
  }

  label.btn input {
    position: absolute;
    inset: 0;
    opacity: 0;
    cursor: pointer;
  }

  label.btn:focus-within {
    outline: 2px solid var(--action);
    outline-offset: 2px;
  }

  .link {
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }

  .paste {
    display: grid;
    gap: 0.5rem;
    margin-top: 1rem;
  }

  textarea {
    width: 100%;
    padding: 0.625rem 0.75rem;
    border: 1px solid var(--line);
    border-radius: calc(var(--radius) / 2);
    background: var(--bg);
    color: var(--ink);
    font-family: var(--font-mono);
    font-size: 0.875rem;
  }

  .problem {
    margin: 0.75rem 0 0;
    color: var(--danger);
    line-height: 1.45;
  }

  .bar {
    height: 0.375rem;
    margin: 0.75rem 0 0.375rem;
    border-radius: 999px;
    background: var(--sunk);
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
    background: var(--action);
    transform-origin: left;
  }
</style>
