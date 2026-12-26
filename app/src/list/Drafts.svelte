<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Browse's Drafts: cards an assistant or another app wrote, and changes
     they suggested, each with who wrote it and what from. A draft's edge is
     dashed until it is kept, as a suggested field's is beside the card's
     own. Keep and Discard each, or all; Discard all asks first. -->
<script lang="ts">
  import CardHtml from "../card/CardHtml.svelte";
  import { MOST_DRAFTS_SHOWN, type DraftCard, type DraftNote } from "../core/api";
  import { useApp } from "../nav/context";

  const { onempty }: { onempty: () => void } = $props();
  const { library } = useApp();

  /** Drafts shown a page at a time, each drawing its card in full. */
  const PAGE = 20;

  /** Every waiting id as last read: what Keep all and Discard all act on. */
  let ids = $state.raw<readonly string[] | null>(null);
  let cards = $state.raw<readonly DraftCard[]>([]);
  let showing = $state(PAGE);
  let failed = $state(false);
  let asking = $state(false);
  let busy = $state(false);
  /** How many the last Keep or Discard left waiting because they changed since they showed. */
  let changed = $state(0);
  /** Bumped by Try again: reads the list afresh. */
  let tries = $state(0);
  let reads = 0;

  $effect(() => {
    void library.changes;
    void tries;
    const want = showing;
    const read = ++reads;
    void (async () => {
      try {
        const all = await library.core.draftIds();
        // In reads of at most what one read takes.
        const shown: DraftCard[] = [];
        for (let from = 0; from < Math.min(want, all.length); from += MOST_DRAFTS_SHOWN) {
          shown.push(...(await library.core.draftCards(all.slice(from, Math.min(want, from + MOST_DRAFTS_SHOWN)))));
        }
        if (read !== reads) return;
        ids = all;
        cards = shown;
        failed = false;
        if (all.length === 0) onempty();
      } catch {
        if (read === reads) failed = true;
      }
    })();
  });

  const drafts = $derived(cards.filter((c) => c.draft !== null).length);
  /** Every waiting card's kind is only known for those drawn; the count says what waits. */
  const total = $derived(ids?.length ?? 0);

  function plural(n: number, one: string, many: string): string {
    return n === 1 ? `1 ${one}` : `${n.toLocaleString("en-AU")} ${many}`;
  }

  function from(note: DraftNote, how: "From" | "Suggested by"): string {
    return note.source === null ? `${how} ${note.by}` : `${how} ${note.by}, in ${note.source}`;
  }

  function deckName(id: string): string {
    return library.deck(id)?.name ?? "";
  }

  async function act(keep: boolean, which: readonly string[]): Promise<void> {
    if (busy || which.length === 0) return;
    busy = true;
    // The last action's count says nothing about this one.
    changed = 0;
    // What showed of each: one changed since is left waiting, to look at again.
    const set = new Set(which);
    const shown = Object.fromEntries(cards.filter((c) => set.has(c.id)).map((c) => [c.id, c.version]));
    try {
      const counts = await (keep ? library.core.keepCards([...which], shown) : library.core.discardCards([...which], shown));
      changed = counts.changed ?? 0;
      asking = false;
      await library.settle();
    } catch {
      failed = true;
    } finally {
      busy = false;
    }
  }

  const FIELDS = [
    ["front", "Front"],
    ["back", "Back"],
    ["extra", "Extra"],
  ] as const;
</script>

{#if failed}
  <!-- Reads again; a keep or discard that failed isn't repeated, as it may
       have gone through before the failure. -->
  <div class="failed" role="alert" data-drafts-failed>
    <p>Kata couldn't read or change the drafts.</p>
    <button onclick={() => ((failed = false), (tries += 1))}>Try again</button>
  </div>
{:else if ids !== null && total > 0}
  <section class="drafts" data-drafts aria-labelledby="drafts-heading">
    <div class="top">
      <h2 class="section" id="drafts-heading" aria-live="polite">{plural(total, "card waiting", "cards waiting")}</h2>
      <div class="all">
        <button class="keep" disabled={busy} onclick={() => void act(true, ids ?? [])}>Keep all</button>
        <button disabled={busy} onclick={() => (asking = true)}>Discard all</button>
      </div>
    </div>
    {#if asking}
      <div class="ask" role="alertdialog" aria-labelledby="discard-ask" data-discard-ask>
        <p id="discard-ask">Discard all {total.toLocaleString("en-AU")} waiting? Drafts go to Recently deleted. Suggested changes are dropped, and their cards stay as they are.</p>
        <div class="all">
          <button class="danger" disabled={busy} onclick={() => void act(false, ids ?? [])}>Discard {total.toLocaleString("en-AU")}</button>
          <button onclick={() => (asking = false)}>Cancel</button>
        </div>
      </div>
    {/if}
    {#if changed > 0}
      <p class="note changed" role="status" data-changed>
        {changed === 1 ? "1 card" : `${changed.toLocaleString("en-AU")} cards`} changed since {changed === 1 ? "it" : "they"} showed, so {changed === 1 ? "it still waits" : "they still wait"}: look at {changed === 1 ? "it" : "them"} again.
      </p>
    {/if}
    <ol class="list">
      {#each cards as card (card.id)}
        <li>
          {#if card.draft}
            <article class="item draft" data-draft aria-label="Draft: {deckName(card.deck)}">
              <p class="deck">{deckName(card.deck)}</p>
              <div class="face">
                <CardHtml html={card.frontHtml} />
                <hr />
                <CardHtml html={card.backHtml} />
                {#if card.choicesHtml.length > 0}
                  <ul class="choices" aria-label="Other choices" data-choices>
                    {#each card.choicesHtml as choice, i (i)}<li><CardHtml html={choice} /></li>{/each}
                  </ul>
                {/if}
                {#if card.extraHtml}<div class="extra"><CardHtml html={card.extraHtml} /></div>{/if}
              </div>
              {#if card.tags.length > 0}<p class="tags">{card.tags.join(", ")}</p>{/if}
              <p class="from" data-from>{from(card.draft, "From")}</p>
              {#if card.draft.passage}<blockquote data-passage>{card.draft.passage}</blockquote>{/if}
              <div class="all">
                <button class="keep" disabled={busy} onclick={() => void act(true, [card.id])}>Keep</button>
                <button disabled={busy} onclick={() => void act(false, [card.id])}>Discard</button>
              </div>
            </article>
          {:else if card.suggestion}
            {@const change = card.suggestion}
            {@const now = { front: card.frontHtml, back: card.backHtml, extra: card.extraHtml }}
            {@const next = { front: change.frontHtml, back: change.backHtml, extra: change.extraHtml }}
            <article class="item" data-suggestion aria-label="Suggested change: {deckName(card.deck)}">
              <p class="deck">{deckName(card.deck)}</p>
              <p class="from" data-from>{from(change.note, "Suggested by")}</p>
              {#each FIELDS as [field, name] (field)}
                {@const suggested = next[field]}
                {#if suggested !== null}
                  <div class="field" data-field={field}>
                    <p class="name">{name}</p>
                    <div class="pair">
                      <div class="now" data-now><span class="was">Now</span><CardHtml html={now[field]} /></div>
                      <div class="next" data-suggested><span class="was">Suggested</span><CardHtml html={suggested} /></div>
                    </div>
                  </div>
                {/if}
              {/each}
              {#if change.tags !== null}
                <div class="field" data-field="tags">
                  <p class="name">Tags</p>
                  <div class="pair">
                    <div class="now" data-now><span class="was">Now</span>{card.tags.join(", ") || "None"}</div>
                    <div class="next" data-suggested><span class="was">Suggested</span>{change.tags.join(", ") || "None"}</div>
                  </div>
                </div>
              {/if}
              {#if change.note.passage}<blockquote data-passage>{change.note.passage}</blockquote>{/if}
              <div class="all">
                <button class="keep" disabled={busy} onclick={() => void act(true, [card.id])}>Keep</button>
                <button disabled={busy} onclick={() => void act(false, [card.id])}>Discard</button>
              </div>
            </article>
          {/if}
        </li>
      {/each}
    </ol>
    {#if cards.length < total}
      <button class="more" onclick={() => (showing += PAGE)}>Show more ({(total - cards.length).toLocaleString("en-AU")} more)</button>
    {/if}
    <p class="note">{drafts > 0 ? "Drafts aren't studied until you keep them." : "A suggested change replaces the card's fields only if you keep it."}</p>
  </section>
{/if}

<style>
  .drafts {
    margin-bottom: 1.5rem;
  }

  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    margin-bottom: 0.75rem;
  }

  /* Level with the buttons beside it. */
  .top .section {
    margin: 0;
    padding: 0;
    box-shadow: none;
  }

  .all {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
  }

  button {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    font-weight: 600;
    cursor: pointer;
  }

  button:disabled {
    opacity: 0.6;
    cursor: default;
  }

  .keep {
    background: var(--action);
    color: var(--action-ink);
  }

  .danger {
    background: var(--danger);
    color: var(--action-ink);
  }

  .ask {
    display: grid;
    gap: 0.625rem;
    margin-bottom: 0.75rem;
    padding: 0.875rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-raised);
  }

  .ask p {
    margin: 0;
  }

  .list {
    display: grid;
    gap: 0.75rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .item {
    display: grid;
    gap: 0.625rem;
    padding: 0.875rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  /* Not kept yet: the card's edge is dashed. */
  .draft {
    box-shadow: none;
    outline: 1.5px dashed var(--line);
    outline-offset: -1.5px;
  }

  .deck,
  .name,
  .was {
    margin: 0;
    color: var(--muted);
    font-size: 0.75rem;
    font-weight: 600;
  }

  .face hr {
    margin: 0.5rem 0;
    border: 0;
    border-top: 1px solid var(--rule);
  }

  .choices {
    margin: 0.5rem 0 0;
    padding-left: 1.25rem;
    color: var(--muted);
  }

  .extra {
    margin-top: 0.5rem;
    color: var(--muted);
  }

  .tags {
    margin: 0;
    font-size: 0.8125rem;
  }

  .from {
    margin: 0;
    font-size: 0.8125rem;
    font-weight: 600;
  }

  blockquote {
    margin: 0;
    padding: 0.5rem 0.75rem;
    border-inline-start: 3px solid var(--rule);
    color: var(--muted);
    font-size: 0.8125rem;
    white-space: pre-wrap;
    max-height: 10rem;
    overflow: auto;
  }

  .pair {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(14rem, 1fr));
    gap: 0.5rem;
    margin-top: 0.25rem;
  }

  .now,
  .next {
    display: grid;
    gap: 0.25rem;
    padding: 0.5rem 0.625rem;
    border-radius: 0.5rem;
  }

  .now {
    background: var(--soft);
  }

  /* The suggestion isn't kept yet: dashed, as a draft is. */
  .next {
    outline: 1.5px dashed var(--line);
    outline-offset: -1.5px;
  }

  .more {
    margin-top: 0.75rem;
  }

  .failed {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.75rem;
  }

  .failed p {
    margin: 0;
  }

  .note {
    margin: 0.75rem 0 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }
</style>
