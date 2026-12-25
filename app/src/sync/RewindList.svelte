<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Rewind (decision 71): the ends of the hours with changes, by day; a
     preview on picking one; "Rewind to here" with its progress; and, for a
     day after, "Undo this rewind". The newest point is where the library
     is now, so it isn't offered. -->
<script lang="ts">
  import type { RewindDone, RewindPoint, RewindPreview, RewindProgress } from "../core/api";
  import { dayIn } from "../core/zoned";
  import { useApp } from "../nav/context";
  import { clockWords, dayWords } from "../nav/days";
  import { previewLines } from "./words";

  const HOUR_MS = 3_600_000;
  const DAY_MS = 24 * HOUR_MS;
  const SHOWN = 24;
  const PROGRESS_MS = 250;

  const { library } = useApp();
  let points = $state.raw<readonly RewindPoint[] | null>(null);
  let done = $state.raw<readonly RewindDone[]>([]);
  let picked = $state.raw<RewindPoint | null>(null);
  let preview = $state.raw<RewindPreview | null>(null);
  let shown = $state(SHOWN);
  let running = $state(false);
  let progress = $state.raw<RewindProgress | null>(null);
  let result = $state<string | null>(null);
  let problem = $state<string | null>(null);
  // The points' own failure, cleared when they next read.
  let unread = $state(false);
  let now = $state(Date.now());
  let reads = 0;
  let previews = 0;

  const zone = $derived(library.day.zone);
  const today = $derived(dayIn(zone, now).localDay);

  async function read() {
    const asked = ++reads;
    try {
      const [found, rewound] = await Promise.all([library.core.rewindPoints(), library.core.rewinds()]);
      if (asked !== reads) return;
      points = found.slice(1);
      done = rewound;
      unread = false;
      now = Date.now();
      if (picked !== null && !points.some((p) => p.key === picked?.key)) picked = null;
    } catch {
      if (asked === reads) unread = true;
    }
  }

  $effect(() => {
    void library.changes;
    void read();
  });

  /** When the point's hour ended: the library as it was then. */
  const endOf = (p: RewindPoint) => p.hourMs + HOUR_MS;
  const dayOf = (ms: number) => dayIn(zone, ms).localDay;

  function onDay(ms: number): string {
    const words = dayWords(dayOf(ms), today);
    return ["Today", "Yesterday", "Tomorrow"].includes(words) ? words.toLowerCase() : `on ${words}`;
  }

  const days = $derived.by(() => {
    const grouped: { day: number; points: RewindPoint[] }[] = [];
    for (const point of (points ?? []).slice(0, shown)) {
      const day = dayOf(endOf(point));
      const last = grouped.at(-1);
      if (last?.day === day) last.points.push(point);
      else grouped.push({ day, points: [point] });
    }
    return grouped;
  });

  const undoable = $derived(done.filter((d) => now - d.atMs < DAY_MS));

  async function pick(point: RewindPoint) {
    picked = point;
    preview = null;
    result = null;
    problem = null;
    const asked = ++previews;
    try {
      const found = await library.core.rewindPreview(point.key);
      if (asked === previews) preview = found;
    } catch {
      if (asked === previews) problem = "Kata couldn't count what this rewind would change.";
    }
  }

  async function rewindTo(key: string, said: string) {
    if (running) return;
    running = true;
    result = null;
    problem = null;
    const watch = setInterval(() => {
      void library.core.rewindProgress().then((p) => {
        if (running) progress = p;
      });
    }, PROGRESS_MS);
    try {
      await library.core.rewind(key);
      result = said;
      picked = null;
      preview = null;
    } catch {
      problem = "Kata couldn't rewind. Nothing was changed; try again.";
    } finally {
      clearInterval(watch);
      running = false;
      progress = null;
      await library.settle();
      await read();
    }
  }
</script>

<section aria-labelledby="rewind-heading" data-rewind>
  <h2 id="rewind-heading" class="section">Rewind</h2>
  <p class="note top">Set the whole library back to how it was at the end of an hour. A rewind syncs like any change, and can be undone.</p>
  {#if points !== null && points.length === 0}
    <p class="empty" data-rewind-none>Nothing to rewind yet. Each hour you make changes in becomes a point to go back to.</p>
  {:else if points !== null}
    <div class="days">
      {#each days as { day, points: hours } (day)}
        <div class="day">
          <h3 class="day-name" data-rewind-day>{dayWords(day, today)}</h3>
          <div class="hours">
            {#each hours as point (point.key)}
              <button class="hour" data-rewind-point aria-pressed={picked?.key === point.key} disabled={running} onclick={() => pick(point)}>{clockWords(endOf(point))}</button>
            {/each}
          </div>
        </div>
      {/each}
    </div>
    {#if points.length > shown}
      <button class="more" onclick={() => (shown += 2 * SHOWN)}>Show earlier</button>
    {/if}
  {/if}
  {#if picked}
    {@const said = `${clockWords(endOf(picked))} ${onDay(endOf(picked))}`}
    <div class="preview" data-rewind-preview aria-live="polite">
      <p class="what">Rewinding to {said}:</p>
      {#if preview}
        <ul>
          {#each previewLines(preview) as line (line)}<li>{line}</li>{/each}
        </ul>
      {:else}
        <p class="note">Counting what it changes.</p>
      {/if}
      <button class="pill go" disabled={running || preview === null} onclick={() => picked && rewindTo(picked.key, `Rewound to ${said}.`)}>Rewind to here</button>
    </div>
  {/if}
  {#if running}
    <p class="running" data-rewind-progress role="status">
      <progress max={progress?.total || undefined} value={progress && progress.total > 0 ? progress.done : undefined}></progress>
      <span>{progress && progress.total > 0 ? `Rewinding: ${String(progress.done)} of ${String(progress.total)}` : "Rewinding"}</span>
    </p>
  {/if}
  {#if result}<p class="result" role="status" data-rewind-result>{result}</p>{/if}
  {#if unread}<p class="note problem" role="alert">Kata couldn't read the points to rewind to. Try again soon.</p>{/if}
  {#if problem}<p class="note problem" role="alert">{problem}</p>{/if}
  {#if undoable.length > 0}
    <ul class="done">
      {#each undoable as rewind (rewind.atMs + rewind.point)}
        <li data-rewind-done>
          <span>Rewound at {clockWords(rewind.atMs)} {onDay(rewind.atMs)}.</span>
          <button class="pill" disabled={running} onclick={() => rewindTo(rewind.undo, "The rewind is undone.")}>Undo this rewind</button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  p {
    margin: 0;
  }

  .note {
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .top {
    margin-bottom: 0.75rem;
  }

  .problem {
    margin-top: 0.5rem;
    color: var(--danger);
  }

  .empty {
    padding: var(--space-pad);
    border-radius: var(--radius);
    box-shadow: inset 0 0 0 1.5px var(--rule);
    color: var(--muted);
    font-size: 0.875rem;
  }

  .days {
    display: grid;
    gap: 0.75rem;
  }

  .day {
    display: grid;
    gap: 0.375rem;
  }

  /* On the Mac, the day beside its hours. */
  :global(.wide) .day {
    grid-template-columns: 6rem 1fr;
    align-items: start;
    gap: 0.75rem;
  }

  .day-name {
    margin: 0;
    font-size: 0.875rem;
    font-weight: 600;
  }

  :global(.wide) .day-name {
    padding-top: 0.5rem;
  }

  .hours {
    display: flex;
    flex-wrap: wrap;
    gap: 0.375rem;
  }

  .hour {
    min-width: 4.25rem;
    min-height: 2.25rem;
    padding: 0 0.75rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--ink);
    font-family: var(--font-mono);
    font-size: 0.875rem;
    cursor: pointer;
  }

  .hour[aria-pressed="true"] {
    background: var(--action);
    color: var(--action-ink);
  }

  .hour:disabled {
    cursor: default;
  }

  .more {
    margin-top: 0.5rem;
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }

  .preview {
    display: grid;
    gap: 0.5rem;
    justify-items: start;
    margin-top: 0.875rem;
    padding: 0.875rem 1rem;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .what {
    font-weight: 600;
  }

  .preview ul {
    margin: 0;
    padding-inline-start: 1.125rem;
    font-size: 0.875rem;
  }

  .running {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    margin-top: 0.75rem;
    font-size: 0.875rem;
  }

  .running progress {
    width: 10rem;
    accent-color: var(--action);
  }

  .result {
    margin-top: 0.75rem;
    font-weight: 500;
  }

  .done {
    display: grid;
    gap: 0.5rem;
    margin: 0.875rem 0 0;
    padding: 0;
    list-style: none;
  }

  .done li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem 0.75rem;
    font-size: 0.875rem;
  }
</style>
