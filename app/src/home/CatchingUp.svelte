<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- With a daily time: what today leaves for later, said calmly, and before
     a holiday the cards to study early if you like (decisions 58, 83, 87). -->
<script lang="ts">
  import type { Today } from "../core/api";
  import { useApp } from "../nav/context";
  import { catchingUpLine, niceLine } from "./ready";

  const { today }: { today: Today | null } = $props();
  const { review } = useApp();
  const n = (count: number) => count.toLocaleString("en-AU");

  const onHoliday = $derived(today === null || today.holidayUntil !== null);
  const catchingUp = $derived(today && !onHoliday ? catchingUpLine(today) : null);
  const nice = $derived(today && !onHoliday && today.budgetMs !== null ? niceLine(today.niceWaiting) : null);
  const early = $derived(today && !onHoliday ? new Set(today.early.map((p) => p.card)).size : 0);
</script>

{#if catchingUp || nice || early > 0}
  <section class="panel" data-catching-up aria-label="Your time">
    {#if catchingUp}<p class="line" data-catching-up-line>{catchingUp}</p>{/if}
    {#if nice}<p class="line muted" data-nice-waiting>{nice}</p>{/if}
    {#if early > 0}
      <div class="early">
        <p class="line muted">{n(early)} {early === 1 ? "card falls" : "cards fall"} due while you're away.</p>
        <button class="early-go" data-study-early onclick={(e) => review.open(e.currentTarget, "flip", { kind: "all" }, "early")}>Study early</button>
      </div>
    {/if}
  </section>
{/if}

<style>
  .panel {
    display: grid;
    gap: 0.375rem;
    margin-top: 0.75rem;
    padding: 0.75rem 1rem;
    border-radius: var(--radius);
    background: var(--sunk);
  }

  .line {
    margin: 0;
    font-size: 0.9375rem;
  }

  .muted {
    color: var(--muted);
    font-size: 0.875rem;
  }

  .early {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 0.75rem;
  }

  .early-go {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    font-weight: 600;
    font-size: 0.875rem;
    cursor: pointer;
  }
</style>
