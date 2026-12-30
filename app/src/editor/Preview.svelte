<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The card being written, as it will be studied: the core renders it,
     and it is asked as review asks it, one prompt at a time. -->
<script lang="ts">
  import { untrack } from "svelte";
  import AskedNames from "../card/AskedNames.svelte";
  import CardHtml from "../card/CardHtml.svelte";
  import { pictureNumbers } from "../card/picture";
  import type { CardInput, CardPreview } from "../core/api";
  import { useApp } from "../nav/context";
  import { clozeNumbers } from "./cloze";

  interface Props {
    card: CardInput;
    /** Whether the answer shows from the start. */
    answered?: boolean;
    /** Its answer stays as it starts: nothing to press for it. */
    fixed?: boolean;
    failedSays?: string;
  }

  const { card, answered = false, fixed = false, failedSays = "Kata couldn't show this card. Go back to writing and try again." }: Props = $props();
  const { library } = useApp();
  let html = $state.raw<CardPreview | null>(null);
  let failed = $state(false);
  let shown = $state((() => answered)());
  let asked = $state(0);

  interface Prompt {
    label: string;
    /** The cloze it asks, on a cloze card, or the box on a picture card. */
    cloze: number | null;
    /** Asked from the back, on a reversed card's second prompt. */
    flipped: boolean;
  }

  const prompts = $derived.by((): Prompt[] => {
    if (card.kind === "cloze" || card.kind === "picture") {
      return (card.kind === "cloze" ? clozeNumbers : pictureNumbers)(card.front).map((n) => ({ label: `Card ${String(n)}`, cloze: n, flipped: false }));
    }
    const first = { label: "Card 1", cloze: null, flipped: false };
    return card.kind === "reversed" ? [first, { label: "Card 2", cloze: null, flipped: true }] : [first];
  });
  const prompt = $derived(prompts[asked] ?? prompts[0]);

  /** What there is to show: the same text in another card is nothing new. */
  const said = $derived(JSON.stringify({ ...card, tags: [] }));
  let reads = 0;

  // It can still be given another type, or replaced by the copy from elsewhere or the next card.
  $effect(() => {
    void said;
    const read = ++reads;
    untrack(() => library.core.previewCard(card)).then(
      (found) => {
        if (read === reads) {
          html = found;
          failed = false;
        }
      },
      () => {
        if (read === reads) failed = true;
      },
    );
  });

  const front = $derived(html ? (prompt?.flipped ? html.backHtml : html.frontHtml) : "");
  const answer = $derived.by(() => {
    if (!html) {
      return "";
    }
    const side = card.kind === "multiple_choice" ? "" : prompt?.flipped ? html.frontHtml : html.backHtml;
    return side + html.extraHtml;
  });
  /** The right answer among the wrong ones, in an order that doesn't give it away. */
  const options = $derived.by(() => {
    if (!html || card.kind !== "multiple_choice") {
      return [];
    }
    const all = [{ html: html.backHtml, right: true }, ...html.choicesHtml.map((h) => ({ html: h, right: false }))];
    const turn = card.front.length % all.length;
    return [...all.slice(turn), ...all.slice(0, turn)];
  });

  function ask(i: number) {
    asked = i;
    shown = answered;
  }
</script>

<div class="preview" data-preview>
  {#if failed}
    <p class="failed" role="alert">{failedSays}</p>
  {:else if html}
    {#if prompts.length > 1}
      <div class="prompts" role="group" aria-label="Which card">
        {#each prompts as p, i (p.label)}
          <button aria-pressed={i === asked} onclick={() => ask(i)}>{p.label}</button>
        {/each}
      </div>
    {/if}
    <div class="front" data-preview-front>
      <CardHtml html={front} ask={prompt?.cloze == null ? null : { cloze: prompt.cloze, shown }} />
    </div>
    {#if card.kind === "typed"}
      <p class="typed" aria-hidden="true">Type the answer</p>
    {/if}
    {#if options.length > 0}
      <ul class="options">
        {#each options as option, i (i)}
          <li data-right={shown && option.right ? "" : undefined}><CardHtml html={option.html} /></li>
        {/each}
      </ul>
    {/if}
    {#if shown && (answer !== "" || card.kind === "picture")}
      <div class="answer" data-preview-answer><AskedNames html={front} asked={prompt?.cloze ?? null} />{#if answer !== ""}<CardHtml html={answer} />{/if}</div>
    {/if}
    {#if !fixed}<button class="show" onclick={() => (shown = !shown)}>{shown ? "Hide answer" : "Show answer"}</button>{/if}
  {/if}
</div>

<style>
  .preview {
    display: grid;
    gap: 0.875rem;
  }

  .prompts {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
  }

  .prompts button,
  .show {
    min-height: 2.25rem;
    padding: 0 0.875rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    cursor: pointer;
  }

  .prompts [aria-pressed="true"],
  .show {
    background: var(--action);
    color: var(--action-ink);
  }

  .show {
    justify-self: start;
  }

  .answer {
    padding-top: 0.875rem;
    box-shadow: inset 0 1.5px 0 var(--danger);
  }

  .typed {
    margin: 0;
    padding: 0.625rem 0.75rem;
    border-radius: 8px;
    background: var(--sunk);
    color: var(--muted);
  }

  .options {
    display: grid;
    gap: 0.375rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .options li {
    padding: 0.5rem 0.75rem;
    border-radius: 8px;
    background: var(--sunk);
  }

  .options [data-right] {
    background: var(--highlight);
    color: var(--highlight-ink);
    box-shadow: inset 0 0 0 1.5px var(--highlight-edge);
  }

  .failed {
    margin: 0;
    color: var(--danger);
  }
</style>
