<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Where a deck is (decision 112): its collection and each deck above it,
     as links back to that level ("Uni › Biology › Week 3"). On a phone a
     long path keeps its last two steps, for room. -->
<script lang="ts">
  import type { DeckSummary } from "../core/api";

  interface Props {
    /** The deck's name, for the path's own. */
    name: string;
    collection: { id: string; name: string } | null;
    /** The decks above it, top first. */
    above: readonly DeckSummary[];
    onopencollection: (id: string | null, from: HTMLElement) => void;
    onopendeck: (id: string, from: HTMLElement) => void;
  }

  const { name, collection, above, onopencollection, onopendeck }: Props = $props();
  type Step = { kind: "collection"; id: string | null; name: string } | { kind: "deck"; id: string; name: string };
  const steps = $derived<Step[]>([{ kind: "collection", id: collection?.id ?? null, name: collection?.name ?? "No collection" }, ...above.map((d) => ({ kind: "deck" as const, id: d.id, name: d.name }))]);
  /** On a phone a path longer than three steps keeps its last two. */
  const cut = $derived(steps.length > 3 ? steps.length - 2 : 0);
</script>

<nav class="path" aria-label="Where {name} is" data-deck-path data-deck-collection>
  {#if cut > 0}<span class="cut" aria-hidden="true">… ›</span>{/if}
  {#each steps as step, i (`${step.kind}/${step.id ?? "none"}`)}
    {#if i > 0}<span class="sep" class:early={i <= cut} aria-hidden="true">›</span>{/if}
    <button class:early={i < cut} dir="auto" data-path-step={step.id ?? "none"} onclick={(e) => (step.kind === "collection" ? onopencollection(step.id, e.currentTarget) : onopendeck(step.id, e.currentTarget))}>{step.name}</button>
  {/each}
</nav>

<style>
  .path {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 0.25rem;
    margin: -1rem 0 1rem;
    color: var(--muted);
    font-size: 0.9375rem;
  }

  button {
    min-height: 2.75rem;
    padding: 0 0.125rem;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    overflow-wrap: anywhere;
    text-decoration: underline;
    text-decoration-color: var(--rule);
    text-underline-offset: 3px;
    cursor: pointer;
  }

  button:hover {
    color: var(--ink);
    text-decoration-color: currentColor;
  }

  .sep,
  .cut {
    flex: none;
  }

  :global(.app:not(.wide)) .early,
  :global(.wide) .cut {
    display: none;
  }
</style>
