<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- With a daily time: what today leaves for later, said calmly, and before
     a holiday the cards to study early if you like (decisions 58, 83, 87). -->
<script lang="ts">
  import type { Today } from "../core/api";
  import { useApp } from "../nav/context";
  import { catchingUpLine, catchingUpRoom, niceLine } from "./ready";

  const { today, days }: { today: Today | null; days: number | null } = $props();
  const { review } = useApp();
  const n = (count: number) => count.toLocaleString("en-AU");

  const onHoliday = $derived(today === null || today.holidayUntil !== null);
  /** Due work waits: the catching-up line comes, read after the counts, into room kept for it so nothing moves. */
  const waits = $derived(today !== null && !onHoliday && today.budgetMs !== null && today.dueLeftOut);
  const catchingUp = $derived(today && waits && days !== null ? catchingUpLine(days, today) : null);
  const nice = $derived(today && !onHoliday && today.budgetMs !== null ? niceLine(today.niceWaiting) : null);
  const early = $derived(today && !onHoliday ? new Set(today.early.map((p) => p.card)).size : 0);
</script>

{#if waits || nice || early > 0}
  <section class="panel" data-catching-up aria-label="Your time">
    {#if today && waits}
      <p class="line held">
        <span class="room" aria-hidden="true">{catchingUpRoom(today)}</span>
        <span data-catching-up-line>{catchingUp ?? ""}</span>
      </p>
    {/if}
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
    margin-top: var(--space-head);
    padding: 0.75rem var(--space-pad);
    border-radius: var(--radius);
    background: var(--sunk);
  }

  .line {
    margin: 0;
    font-size: 0.9375rem;
  }

  /* The longest the line can be, unseen, holds its room; the line sits over it. */
  .held {
    display: grid;
  }

  .held > * {
    grid-area: 1 / 1;
  }

  .room {
    visibility: hidden;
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
