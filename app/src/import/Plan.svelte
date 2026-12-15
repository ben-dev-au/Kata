<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The plan: what importing the file would do, before anything is written.
     Changing a choice builds it again. Import writes it, with Stop. -->
<script lang="ts">
  import type { ImportPlan } from "../core/api";
  import Again from "./Again.svelte";
  import Examples from "./Examples.svelte";
  import type { ImportFlow } from "./flow.svelte";
  import { againCounts, importLabel, kindWords, n, notKeptWords, plural, restoresWords, ROLE_WORDS, ROW_KINDS, size, skipWords } from "./words";

  const { flow, plan }: { flow: ImportFlow; plan: ImportPlan } = $props();
  const label = $derived(importLabel(plan));
  const importing = $derived(flow.stage === "importing");
  const run = $derived(flow.run?.state === "running" ? flow.run : null);
  const counts = $derived(againCounts(plan, plan.chosen));
  const custom = $derived(plan.types.filter((t) => !t.stock && t.kind !== "imageOcclusion"));
  const id = $props.id();
</script>

<section class="panel sum" aria-labelledby="{id}-sum" data-plan-summary>
  <h2 id="{id}-sum">{plan.again ? `Update from ${plan.source}` : `From ${plan.source}`}{plan.file ? `: ${plan.file}` : ""}</h2>
  {#if plan.again}
    <p class="row"><span>New cards</span><b data-count="added">{n(plan.again.added)}</b></p>
    <p class="row"><span>Changed in {plan.source}</span><b data-count="changed">{n(plan.again.changed)}</b></p>
    <p class="row"><span>Already here</span><b data-count="same">{n(plan.again.same)}</b></p>
  {:else}
    <p class="row"><span>Decks</span><b data-count="decks">{n(plan.decks.length)}</b></p>
    <p class="row"><span>Cards</span><b data-count="cards">{n(plan.cards)}</b></p>
    {#if plan.progress.answers > 0}<p class="row"><span>Reviews</span><b data-count="answers">{n(plan.progress.answers)}</b></p>{/if}
    {#if plan.media.images + plan.media.sounds > 0}
      <p class="row"><span>Images and sounds</span><b>{n(plan.media.images + plan.media.sounds)} <small>{size(plan.media.keptBytes)}</small></b></p>
    {/if}
  {/if}

  {#if importing && run}
    <div class="bar" role="progressbar" aria-label="Adding cards" aria-valuemin="0" aria-valuemax={run.total} aria-valuenow={run.done}>
      <i style:transform="scaleX({run.total === 0 ? 0 : run.done / run.total})"></i>
    </div>
    <p class="note" aria-live="polite" data-import-progress>
      {flow.stopping ? `Stopping after this batch… ${n(run.done)} of ${n(run.total)}` : `Adding cards… ${n(run.done)} of ${n(run.total)}`}
    </p>
    <div class="acts">
      <button type="button" class="btn" disabled={flow.stopping} onclick={() => void flow.stop()} data-import-stop>Stop</button>
    </div>
  {:else}
    <div class="acts">
      {#if label}
        <button type="button" class="btn go" disabled={flow.planning} onclick={() => void flow.start()} data-import-go>{label}</button>
      {:else}
        <button type="button" class="btn" disabled data-import-go>Nothing new to import</button>
      {/if}
      <button type="button" class="link" onclick={() => void flow.restart()}>Choose another file</button>
    </div>
    <p class="note">Nothing changes until you import.</p>
  {/if}
  {#if flow.problem}<p class="problem" role="alert">{flow.problem}</p>{/if}
</section>

{#if plan.again}
  <Again {plan} disabled={importing} onchoose={(choice) => void flow.again(choice)} />
{/if}

{#if plan.columns}
  {@const columns = plan.columns}
  <section class="panel" aria-labelledby="{id}-cols" data-columns>
    <h2 id="{id}-cols">Columns</h2>
    <div class="table" role="group" aria-labelledby="{id}-cols">
      {#each columns.names as name, i (i)}
        <label class="col">
          <span>{name}</span>
          <select value={columns.roles[i] ?? "skip"} disabled={importing} onchange={(e) => void flow.role(i, (e.currentTarget as HTMLSelectElement).value as keyof typeof ROLE_WORDS)} data-role={i}>
            {#each Object.entries(ROLE_WORDS) as [role, words] (role)}
              <option value={role}>{words}</option>
            {/each}
          </select>
          {#each columns.sample as row, r (r)}
            <small dir="auto">{row[i] ?? ""}</small>
          {/each}
        </label>
      {/each}
    </div>
    <label class="kind">
      Each row makes a
      <select value={columns.kind} disabled={importing} onchange={(e) => void flow.kind((e.currentTarget as HTMLSelectElement).value as (typeof ROW_KINDS)[number])} data-row-kind>
        {#each ROW_KINDS as kind (kind)}
          <option value={kind}>{kindWords(kind)}</option>
        {/each}
      </select>
      card. A row with a cloze makes a cloze card.
    </label>
  </section>
{/if}

{#if plan.decks.length > 0}
  <section class="panel" aria-labelledby="{id}-where" data-where>
    <h2 id="{id}-where">Where cards go</h2>
    <p class="note">{plan.joins ? `Into ${plan.collection}, a collection already here.` : `Into a new collection, ${plan.collection}.`}</p>
    {#if plan.comesBack.length > 0}<p class="note" data-comes-back>{restoresWords(plan.comesBack)}</p>{/if}
    <ul class="list">
      {#each plan.decks as deck (deck.path.join("\u0000"))}
        <li><span dir="auto">{deck.name}</span><b>{plural(deck.cards, "card")}</b></li>
      {/each}
    </ul>
  </section>
{/if}

{#if plan.types.length > 0}
  <section class="panel" aria-labelledby="{id}-types" data-types>
    <h2 id="{id}-types">Card types</h2>
    <ul class="list">
      {#each plan.types as type, i (i)}
        <li>
          <span><span dir="auto">{type.name}</span> becomes {kindWords(type.kind)}</span>
          <b>{plural(type.notes, "note")}</b>
        </li>
      {/each}
    </ul>
    {#each custom as type, i (i)}
      <p class="note">
        {type.name}: {type.fields.filter((f) => f.side !== "out").map((f) => `${f.name} on the ${f.side}`).join(", ")}{type.fields.some((f) => f.side === "out")
          ? `. ${type.fields.filter((f) => f.side === "out").map((f) => f.name).join(", ")} isn't on your ${plan.source} card, so it's left out`
          : ""}.{type.styled ? ` Its ${plan.source} styling isn't imported.` : ""}
      </p>
    {/each}
  </section>
{/if}

{#if !plan.again && plan.progress.answers > 0}
  <section class="panel" aria-labelledby="{id}-progress" data-progress>
    <h2 id="{id}-progress">Your progress</h2>
    <p class="note">{plural(plan.progress.answers, "review")} come with your cards, and each card's memory is worked out from its history.</p>
    {#if plan.progress.overdue > 0}
      <p class="note">{plural(plan.progress.overdue, "card")} {plan.progress.overdue === 1 ? "was" : "were"} due in {plan.source} before today. They come back gently, within your daily time.</p>
    {/if}
    {#if plan.progress.suspended > 0}
      <p class="note">{plural(plan.progress.suspended, "card")} {plan.progress.suspended === 1 ? "comes" : "come"} in paused, as {plan.progress.suspended === 1 ? "it was" : "they were"} in {plan.source}.</p>
    {/if}
  </section>
{/if}

{#if plan.content.maths + plan.content.codeBlocks + plan.content.colour + plan.content.keptHtml + plan.content.removed + plan.content.readAsText > 0 || plan.examples.length > 0}
  <section class="panel" aria-labelledby="{id}-content" data-content>
    <h2 id="{id}-content">Content</h2>
    <ul class="facts">
      {#if plan.content.codeBlocks > 0}<li>{plural(plan.content.codeBlocks, "code block")} become code blocks here.</li>{/if}
      {#if plan.content.maths > 0}<li>{plural(plan.content.maths, "card")} with maths, written the way this app writes it.</li>{/if}
      {#if plan.content.colour > 0}<li>{plural(plan.content.colour, "card")} with coloured text, kept as highlighted.</li>{/if}
      {#if plan.content.keptHtml > 0}<li>{plural(plan.content.keptHtml, "card")} with a table Markdown can't hold, kept as HTML.</li>{/if}
      {#if plan.content.removed > 0}<li>{plural(plan.content.removed, "card")} had a video, web page or script, which isn't imported; the rest of the card is.</li>{/if}
      {#if plan.content.readAsText > 0}<li>{plural(plan.content.readAsText, "field")} too tangled to convert, kept as plain text.</li>{/if}
    </ul>
    {#if plan.examples.length > 0}<Examples examples={plan.examples} source={plan.source} />{/if}
  </section>
{/if}

{#if plan.skipped.length > 0 || plan.media.notKept.length > 0}
  <section class="panel" aria-labelledby="{id}-out" data-left-out>
    <h2 id="{id}-out">Left out</h2>
    <ul class="facts">
      {#each plan.skipped as s, i (i)}<li data-skipped={s.why}>{skipWords(s.why, s.count)}</li>{/each}
      {#each plan.media.notKept as item, i (i)}<li><code>{item.name}</code>: {notKeptWords(item)}.</li>{/each}
    </ul>
  </section>
{/if}

{#if plan.again && counts.add + counts.update === 0}
  <p class="note">There's nothing new in this file.</p>
{/if}

<style>
  .panel {
    padding: 1.125rem 1.25rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  h2 {
    margin: 0 0 0.5rem;
    font-size: 1.0625rem;
    font-weight: 700;
    overflow-wrap: anywhere;
  }

  .row {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    margin: 0;
    padding: 0.375rem 0;
    border-bottom: 1px solid var(--rule);
  }

  .row b {
    font-variant-numeric: tabular-nums;
  }

  small {
    color: var(--muted);
    font-weight: 400;
  }

  .note {
    margin: 0.5rem 0 0;
    color: var(--muted);
    line-height: 1.45;
  }

  .acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
    margin-top: 1rem;
  }

  .btn {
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

  .btn:disabled {
    opacity: 0.45;
    cursor: default;
  }

  .link {
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }

  .problem {
    margin: 0.75rem 0 0;
    color: var(--danger);
  }

  .bar {
    height: 0.375rem;
    margin-top: 1rem;
    border-radius: 999px;
    background: var(--sunk);
    overflow: hidden;
  }

  .bar i {
    display: block;
    height: 100%;
    background: var(--action);
    transform-origin: left;
    transition: transform 0.2s ease-out;
  }

  @media (prefers-reduced-motion: reduce) {
    .bar i {
      transition: none;
    }
  }

  .list,
  .facts {
    margin: 0.5rem 0 0;
    padding: 0;
    list-style: none;
  }

  .list li {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.375rem 0;
    border-bottom: 1px solid var(--rule);
  }

  .list b {
    flex: none;
    color: var(--muted);
    font-weight: 500;
  }

  .facts li {
    padding: 0.25rem 0;
    line-height: 1.45;
  }

  .table {
    display: flex;
    gap: 0.75rem;
    overflow-x: auto;
  }

  .col {
    display: grid;
    align-content: start;
    gap: 0.25rem;
    min-width: 9rem;
  }

  .col small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  select {
    min-height: 2.25rem;
    border: 1px solid var(--line);
    border-radius: calc(var(--radius) / 2);
    background: var(--bg);
    color: var(--ink);
    font: inherit;
  }

  .kind {
    display: block;
    margin-top: 0.75rem;
    line-height: 2.5;
  }
</style>
