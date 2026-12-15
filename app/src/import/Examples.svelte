<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Before and after: a few cards for each kind of change, the source's own
     fields beside the card as it will be studied here. -->
<script lang="ts">
  import type { CardPreview, ImportPlan } from "../core/api";
  import CardHtml from "../card/CardHtml.svelte";
  import { useApp } from "../nav/context";
  import { Latest } from "./latest";
  import { EXAMPLE_WORDS } from "./words";

  const { examples, source }: { examples: ImportPlan["examples"]; source: string } = $props();
  const { library } = useApp();
  let kind = $state(0);
  let at = $state(0);
  let preview = $state.raw<CardPreview | null>(null);
  let failed = $state(false);
  const id = $props.id();

  const set = $derived(examples[Math.min(kind, examples.length - 1)]);
  const card = $derived(set?.cards[Math.min(at, set.cards.length - 1)]);

  // Stepping on before a preview comes back shows only the card stepped to.
  const asking = new Latest();
  $effect(() => {
    const after = card?.after;
    preview = null;
    failed = false;
    if (!after) {
      asking.cancel();
      return;
    }
    asking.run(
      library.core.previewCard({ kind: after.kind, front: after.front, back: after.back, extra: after.extra, choices: [] }),
      (shown) => (preview = shown),
      () => (failed = true),
    );
  });
</script>

<div class="examples" data-examples>
  <div class="nav">
    <label>
      <span class="hidden">Which examples</span>
      <select
        value={kind}
        onchange={(e) => {
          kind = Number((e.currentTarget as HTMLSelectElement).value);
          at = 0;
        }}
      >
        {#each examples as ex, i (i)}
          <option value={i}>{EXAMPLE_WORDS[ex.what] ?? ex.what} ({ex.cards.length})</option>
        {/each}
      </select>
    </label>
    {#if set && set.cards.length > 1}
      <span class="count">{at + 1} of {set.cards.length}</span>
      <button type="button" class="step" aria-label="Previous example" disabled={at === 0} onclick={() => (at -= 1)}>‹</button>
      <button type="button" class="step" aria-label="Next example" disabled={at >= set.cards.length - 1} onclick={() => (at += 1)}>›</button>
    {/if}
  </div>
  {#if card}
    <div class="panes">
      {#if card.before.length > 0}
        <section class="pane" aria-labelledby="{id}-before" data-before>
          <h3 id="{id}-before">In {source}</h3>
          {#each card.before as field, f (f)}
            <p class="field"><small>{field.name}</small><span dir="auto">{field.text}</span></p>
          {/each}
        </section>
      {/if}
      <section class="pane here" aria-labelledby="{id}-after" data-after>
        <h3 id="{id}-after">Here</h3>
        {#if failed}
          <p class="note">This card couldn't be shown.</p>
        {:else if preview}
          <CardHtml html={preview.frontHtml} />
          {#if preview.backHtml}<hr /><CardHtml html={preview.backHtml} />{/if}
          {#if preview.extraHtml}<CardHtml html={preview.extraHtml} />{/if}
        {/if}
      </section>
    </div>
  {/if}
</div>

<style>
  .examples {
    margin-top: 0.75rem;
  }

  .nav {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  select {
    min-height: 2.25rem;
    border: 1px solid var(--line);
    border-radius: calc(var(--radius) / 2);
    background: var(--bg);
    color: var(--ink);
    font: inherit;
  }

  .count {
    color: var(--muted);
  }

  .step {
    min-width: 2.25rem;
    min-height: 2.25rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    font: inherit;
    cursor: pointer;
  }

  .panes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(15rem, 1fr));
    gap: 0.75rem;
    margin-top: 0.75rem;
  }

  .pane {
    padding: 0.75rem 0.875rem;
    border-radius: calc(var(--radius) / 1.5);
    background: var(--bg);
    box-shadow: inset 0 0 0 1px var(--line);
    overflow-wrap: anywhere;
  }

  .here {
    background: var(--surface);
    box-shadow: var(--shadow-raised);
  }

  h3 {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .field {
    display: grid;
    margin: 0 0 0.5rem;
    font-family: var(--font-mono);
    font-size: 0.8125rem;
    white-space: pre-wrap;
  }

  .field small {
    color: var(--muted);
    font-family: var(--font-sans);
  }

  hr {
    border: 0;
    border-top: 1px solid var(--rule);
  }

  .note {
    color: var(--muted);
  }
</style>
