<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The end of a session: what it did, on a lined summary card. In
     review, the sheets left over knock square, mastered counts up from
     where it began, and the Done stamp lands; then the next review's date.
     In practice, how many were right first time. -->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import DateStamp from "../home/DateStamp.svelte";
  import { stampText } from "../home/stamp";
  import { calendarDate } from "../nav/day";
  import { DURATION } from "../motion/spring";
  import type { NextDue } from "../core/api";
  import type { SessionSummary } from "./session.svelte";

  interface Props {
    /** A practice mode (typed answer, multiple choice, match), not review. */
    practice: boolean;
    /** The session took every deck, not one. */
    everyDeck: boolean;
    /** It ended before the day was shown to be done (at Cards per session, or with the day unread). */
    early: boolean;
    /** The deck's name, or "Today". */
    name: string;
    summary: SessionSummary;
    minutes: number;
    /** When the next review is due, with the date the core counts it on, once known. */
    next: NextDue | null;
    /** The date the session finished on, as the core counted it (days since 1970), or `null` until it is known: the stamp waits, unseen. */
    date: number | null;
    reduced: boolean;
  }

  const { practice, everyDeck, early, name, summary, minutes, next, date, reduced }: Props = $props();

  /** How long after the card shows the stamp lands, once the sheets are squared. */
  const STAMP_DELAY = 620;
  /** The leftover sheets, as they lie, and once knocked square. */
  const SHEETS = [
    { lie: "translate(-9px, 14px) rotate(-4deg)", square: "translate(0, 9px)" },
    { lie: "translate(8px, 9px) rotate(3.4deg)", square: "translate(0, 6px)" },
    { lie: "translate(-5px, 4px) rotate(-2.2deg)", square: "translate(0, 3px)" },
  ];

  const cards = (n: number) => `${n.toLocaleString("en-AU")} ${n === 1 ? "card" : "cards"}`;
  // Done for today only once the day is shown to be done; ended early, it is done for now: Home may offer more.
  const title = $derived(practice ? "Practice done" : everyDeck && !early ? "Done for today" : "Done for now");
  const gain = $derived(summary.nowMastered - summary.startMastered);
  /**
   * The first date given, kept: a midnight passing while the card shows
   * leaves the stamp as it was. Until there is one the stamp is unseen, so
   * its words never change once shown.
   */
  // svelte-ignore state_referenced_locally
  let finishedOn = $state(date);
  $effect.pre(() => {
    if (finishedOn === null && date !== null) {
      finishedOn = date;
    }
  });
  const stamp = $derived(finishedOn === null ? "DONE" : `DONE ${stampText(calendarDate(finishedOn)).split(" ").slice(1).join(" ")}`);
  /** When the card showed, so a stamp whose date comes late still lands after the sheets are squared. */
  const shownAt = performance.now();
  /** The stamp lands once, when its date is first known. */
  let landed = false;

  let sheets: HTMLElement[] = $state([]);
  let stampEl: HTMLElement | undefined = $state();
  let nextEl: HTMLElement | undefined = $state();
  /** Mastered as shown: from where the session began, up to where it is now. */
  // svelte-ignore state_referenced_locally
  let counted = $state(summary.startMastered);
  let counting = 0;

  // Count up to each new figure, quickly; at once with reduce motion.
  $effect(() => {
    const to = summary.nowMastered;
    const from = untrack(() => counted);
    if (reduced || from === to) {
      counted = to;
      return;
    }
    const begun = performance.now();
    const step = (now: number) => {
      const t = Math.min(1, (now - begun) / DURATION);
      counted = Math.round(from + (to - from) * (1 - (1 - t) ** 3));
      if (t < 1) {
        counting = requestAnimationFrame(step);
      }
    };
    counting = requestAnimationFrame(step);
    return () => cancelAnimationFrame(counting);
  });

  onMount(() => {
    if (reduced || practice) {
      return;
    }
    sheets.forEach((sheet, i) => {
      const { lie, square } = SHEETS[i] ?? { lie: "none", square: "none" };
      sheet.animate([{ transform: lie }, { transform: square }], { duration: 220, delay: 300 + i * 30, easing: "cubic-bezier(.3,1.3,.5,1)", fill: "backwards" });
    });
  });

  // The stamp lands once its date is known: on time when it is known at once, at once when it comes later.
  $effect(() => {
    if (!stampEl || finishedOn === null || landed) {
      return;
    }
    landed = true;
    if (reduced) {
      return;
    }
    stampEl.animate(
      [
        { opacity: 0, transform: "rotate(-16deg) scale(1.7)" },
        { opacity: 1, transform: "rotate(-7deg) scale(.94)", offset: 0.72 },
        { opacity: 1, transform: "rotate(-7deg) scale(1)" },
      ],
      { duration: 240, delay: Math.max(0, STAMP_DELAY - (performance.now() - shownAt)), easing: "cubic-bezier(.5,0,.8,.6)", fill: "backwards" },
    );
  });

  // The next review's line fades in once it is known (not before the stamp lands).
  $effect(() => {
    if (nextEl && !reduced) {
      nextEl.animate([{ opacity: 0, transform: "translateY(4px)" }, { opacity: 1, transform: "none" }], { duration: 220, delay: 900, fill: "backwards" });
    }
  });
</script>

<div class="done" data-review-done>
  <h2>{title}</h2>
  <p class="sub">
    {practice ? `${String(summary.rightFirstTime)} of ${String(summary.answered)} right first time.` : `${cards(summary.answered)}. Sleep does the rest.`}
  </p>
  <div class="wrap">
    {#if !practice}
      {#each SHEETS as sheet, i (i)}
        <span class="sheet" aria-hidden="true" style:transform={sheet.square} bind:this={sheets[i]}></span>
      {/each}
    {/if}
    <div class="summary" data-summary>
      <p class="name" data-summary-name dir="auto">{name}</p>
      {#if practice}
        <p class="row" data-row="practised"><span>Practised</span><b>{cards(summary.answered)}</b></p>
        <p class="row" data-row="right"><span>Right first time</span><b>{summary.rightFirstTime}</b></p>
      {:else}
        <p class="row" data-row="reviewed"><span>Reviewed</span><b>{cards(summary.answered)}</b></p>
        <p class="row" data-row="mastered">
          <span>Mastered</span><b
            ><span data-count data-from={summary.startMastered}>{counted.toLocaleString("en-AU")}</span>, {gain >= 0 ? "up" : "down"}
            {Math.abs(gain)}</b
          >
        </p>
        <p class="row" data-row="time"><span>Time</span><b>{minutes} min</b></p>
        <span class="stamp" data-done-stamp style:visibility={finishedOn === null ? "hidden" : null} bind:this={stampEl}>{stamp}</span>
      {/if}
    </div>
  </div>
  {#if !practice && next !== null}
    <p class="next" data-next bind:this={nextEl}>Next review <DateStamp day={calendarDate(next.localDay)} /></p>
  {/if}
</div>

<style>
  .done {
    display: grid;
    gap: 0.375rem;
    padding: 0.5rem 0.375rem 2.5rem;
  }

  h2 {
    margin: 0;
    font-weight: 700;
    font-size: 1.6875rem;
    line-height: 1.15;
  }

  .sub {
    margin: 0;
    color: var(--muted);
  }

  .wrap {
    position: relative;
    margin-top: 1.125rem;
  }

  .sheet {
    position: absolute;
    inset: 0;
    border-radius: var(--radius);
    background: var(--soft);
    box-shadow: var(--shadow);
  }

  .summary {
    position: relative;
    padding: 0.875rem 1.125rem 1.125rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .name {
    margin: 0;
    padding-bottom: 0.5rem;
    box-shadow: inset 0 -1.5px 0 var(--danger);
    font-family: var(--font-mono);
    font-weight: 700;
    font-size: 1rem;
    overflow-wrap: anywhere;
  }

  .row {
    display: flex;
    justify-content: space-between;
    gap: 0.625rem;
    margin: 0;
    padding: 0.5625rem 0 0.3125rem;
    box-shadow: inset 0 -1px 0 var(--ruled);
    font-size: 0.90625rem;
  }

  .row span {
    color: var(--muted);
  }

  .row b {
    font-family: var(--font-mono);
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .row b span {
    color: var(--ink);
  }

  .stamp {
    position: absolute;
    right: 0.75rem;
    bottom: -1.875rem;
    padding: 0.25rem 0.875rem;
    border: 3px solid currentColor;
    border-radius: 8px;
    color: var(--stamp);
    font-family: var(--font-mono);
    font-weight: 700;
    font-size: 1.375rem;
    letter-spacing: 0.08em;
    white-space: nowrap;
    transform: rotate(-7deg);
    mask-image: url("/ink.png");
    mask-size: 140px 48px;
  }

  .next {
    display: flex;
    align-items: center;
    gap: 0.625rem;
    margin: 2.125rem 0 0;
    color: var(--muted);
    font-size: 0.875rem;
  }
</style>
