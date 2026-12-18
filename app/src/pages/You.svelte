<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<script lang="ts">
  import { applyScheme, saveScheme, savedScheme, type Scheme } from "../styles/scheme";
  import type { StudyMode } from "../core/api";
  import { useApp } from "../nav/context";
  import { WIDTHS } from "../editor/settings.svelte";
  import { CARD_CHOICES } from "../review/settings.svelte";
  import { CURRENT_DAYS, CURRENT_SHARE, DAILY_MINUTES, EARLY_DAYS, FINAL_CARDS, FINAL_DAYS, NEAR_DAYS, NEW_PER_DAY, WEEKDAYS, holidayDates, type NumberChoice } from "../settings/time";
  import { WorkloadSettings, type NumberSetting } from "../settings/workload.svelte";
  import Icon from "../nav/Icon.svelte";
  import { offeredPages } from "../nav/library-pages";
  import PageHead from "./PageHead.svelte";
  import StartAgain from "./StartAgain.svelte";

  const CHOICES: readonly [Scheme, string][] = [
    ["system", "Match system"],
    ["light", "Light"],
    ["dark", "Dark"],
  ];

  const { motion, study, editor, library, router, home } = useApp();
  const time = new WorkloadSettings(library.core, () => library.settle());
  let readFailed = $state(false);
  void time.load().catch(() => (readFailed = true));
  let from = $state("");
  let to = $state("");
  let holidayProblem = $state("");

  async function addHoliday() {
    holidayProblem = "";
    if (from === "" || to === "") {
      holidayProblem = "Choose the first and last day.";
      return;
    }
    if (!(await time.addHoliday(from, to))) {
      holidayProblem = "A holiday ends on or after the day it starts.";
      return;
    }
    from = "";
    to = "";
  }

  /** The Markdown markers each button and shortcut can insert; every one renders the same. */
  const STYLES = [
    ["bold", "Bold", ["**", "__"]],
    ["italic", "Italic", ["*", "_"]],
    ["bullet", "List bullet", ["-", "*", "+"]],
  ] as const;

  /** Each mode as "Cards per session" names it. */
  const MODES: readonly [StudyMode, string][] = [
    ["flip", "Review due"],
    ["typed", "Typed answer"],
    ["multiple_choice", "Multiple choice"],
    ["match", "Match"],
    ["cram", "Cram"],
  ];
  let scheme = $state<Scheme>(savedScheme());
  /** How sync stands, under its link. */
  let syncLine = $state("");
  $effect(() => {
    void library.changes;
    library.core.syncStatus().then(
      (status) => (syncLine = status.line),
      () => (syncLine = ""),
    );
  });

  function choose(next: Scheme) {
    scheme = next;
    applyScheme(next);
    saveScheme(next);
  }

  /** The web demo: whether what is done here is kept in this browser; unknown until it says. */
  let kept = $state<boolean | null>(null);
  $effect(() => {
    library.core.keepsProgress?.().then(
      (answer) => (kept = answer),
      () => (kept = null),
    );
  });
</script>

{#snippet numbers(id: string, label: string, key: NumberSetting, choices: readonly NumberChoice[], note: string)}
  {#if time.workload}
    {@const now = time.workload[key]}
    <p class="label" id={id}>{label}</p>
    <div class="choices" role="group" aria-labelledby={id} data-setting={key}>
      {#each choices as [value, words] (value)}
        <button aria-pressed={now === value} onclick={() => void time.setNumber(key, value)}>{words}</button>
      {/each}
    </div>
    <p class="note">{note}</p>
  {/if}
{/snippet}

<PageHead title="You" back={router.previous !== null} onback={() => router.returnToPrevious()} />
<!-- On a phone, the place the Mac's sidebar foot holds. -->
<section class="library" aria-labelledby="library">
  <h2 id="library" class="section">Library</h2>
  <div class="links">
    {#each offeredPages(library.core.capabilities) as { page, label, icon, open } (page)}
      <button class="link" data-page-link={page} onclick={(e) => open(router, e.currentTarget)}><span><Icon name={icon} /><b>{label}</b></span><Icon name="chevron" /></button>
    {/each}
  </div>
</section>
<section aria-labelledby="your-time">
  <h2 id="your-time" class="section">Your time</h2>
  {#if readFailed}
    <p class="note" role="alert">Your time couldn't be read.</p>
  {:else if time.workload}
    {@const w = time.workload}
    <p class="label" id="daily">Daily time</p>
    <div class="choices" role="group" aria-labelledby="daily">
      {#each [null, ...DAILY_MINUTES] as minutes (minutes)}
        <button aria-pressed={w.dailyMinutes === minutes} onclick={() => void time.setDailyMinutes(minutes)}>{minutes === null ? "No limit" : minutes}</button>
      {/each}
    </div>
    <p class="note">{w.dailyMinutes === null ? "Everything due is ready each day." : "Minutes a day. Cards beyond that wait and come back over the next few days."}</p>
    <p class="label" id="easy">Easy days</p>
    <div class="choices" role="group" aria-labelledby="easy">
      {#each WEEKDAYS as [day, short, long] (day)}
        <button class="day" aria-label={long} aria-pressed={w.easyDays.includes(day)} onclick={() => void time.toggleEasyDay(day)}>{short}</button>
      {/each}
    </div>
    <p class="note">Half your daily time on these days.</p>
    <p class="label" id="holidays">Holidays</p>
    {#if w.holidays.length > 0}
      <ul class="holidays" aria-labelledby="holidays">
        {#each w.holidays as holiday (`${holiday.from}/${holiday.to}`)}
          {@const dates = holidayDates(holiday)}
          <li data-holiday>
            <span>{dates}</span>
            <button class="remove" aria-label="Remove holiday {dates}" onclick={() => void time.removeHoliday(holiday)}>Remove</button>
          </li>
        {/each}
      </ul>
    {/if}
    <form
      class="add-holiday"
      onsubmit={(e) => {
        e.preventDefault();
        void addHoliday();
      }}
    >
      <label>From <input type="date" bind:value={from} /></label>
      <label>To <input type="date" bind:value={to} /></label>
      <button class="toggle" type="submit">Add holiday</button>
    </form>
    {#if holidayProblem}<p class="note" role="alert" data-holiday-problem>{holidayProblem}</p>{/if}
    <p class="note">Nothing is asked on a holiday.</p>
    <details class="more">
      <summary>More</summary>
      {@render numbers("share", "Current topics' share", "currentShare", CURRENT_SHARE, "Of your daily time, for cards added lately and decks with a learn-by date coming. Older cards get the rest.")}
      {@render numbers("current", "Cards count as current for", "currentDays", CURRENT_DAYS, "Days after a card is added.")}
      {@render numbers("near", "Learn-by window", "nearDays", NEAR_DAYS, "Days before a learn-by date when current topics get three quarters of the day, while its deck has new cards to learn.")}
      {@render numbers("final", "Last days before a learn-by date", "finalDays", FINAL_DAYS, "Kept for review: the deck's new cards are spread over the days before them. With a daily time.")}
      {#if time.workload}
        {@const now = time.workload.finalCards}
        <p class="label" id="final-cards">In those last days</p>
        <div class="choices" role="group" aria-labelledby="final-cards" data-setting="finalCards">
          {#each FINAL_CARDS as [value, words] (value)}
            <button aria-pressed={now === value} onclick={() => void time.setFinalCards(value)}>{words}</button>
          {/each}
        </div>
        <p class="note">Besides what's due, the cards you're least likely to remember come first.</p>
      {/if}
    </details>
    {#if time.problem}<p class="note" role="alert">{time.problem}</p>{/if}
  {/if}
</section>
<section aria-labelledby="study">
  <h2 id="study" class="section">Study</h2>
  {@render numbers("new-per-day", "New cards a day", "newPerDay", NEW_PER_DAY, "With no daily time. With one, your minutes set how many.")}
  {@render numbers("early", "Study early before a holiday", "earlyDays", EARLY_DAYS, "Home offers the cards that fall due while you're away.")}
  <p class="label" id="grading">Grading buttons</p>
  <div class="choices" role="group" aria-labelledby="grading">
    {#each [[2, "Two"], [4, "Four"]] as const as [count, label] (count)}
      <button aria-pressed={study.buttons === count} onclick={() => (study.buttons = count)}>{label}</button>
    {/each}
  </div>
  <p class="note">Again and Good, or Again, Hard, Good and Easy.</p>
  <p class="label" id="per-session">Cards per session</p>
  <div class="modes" aria-labelledby="per-session" role="group">
    {#each MODES as [mode, name] (mode)}
      <div class="mode">
        <span id="cards-{mode}">{name}</span>
        <div class="choices" role="group" aria-label={name}>
          {#each CARD_CHOICES as count (count)}
            <button aria-pressed={study.cards[mode] === count} onclick={() => study.setCards(mode, count)}>{count === null ? "All" : count}</button>
          {/each}
        </div>
      </div>
    {/each}
  </div>
  <p class="label">Typed answers</p>
  <div class="toggles">
    <button class="toggle" aria-pressed={study.accents === "count"} data-accents onclick={() => (study.accents = study.accents === "count" ? "ignore" : "count")}>Accents count</button>
    <button class="toggle" aria-pressed={study.retry} data-retry onclick={() => (study.retry = !study.retry)}>Retry a wrong typed answer</button>
  </div>
</section>
<section aria-labelledby="editor">
  <h2 id="editor" class="section">Editor</h2>
  <button class="toggle" aria-pressed={editor.source} data-source-mode onclick={() => (editor.source = !editor.source)}>Source mode</button>
  <p class="note">Shows every Markdown mark as typed, instead of hiding them away from the cursor.</p>
  <p class="label" id="markers">Markdown the buttons write</p>
  <div class="modes" aria-labelledby="markers" role="group">
    {#each STYLES as [part, name, markers] (part)}
      <div class="mode">
        <span>{name}</span>
        <div class="choices" role="group" aria-label={name}>
          {#each markers as marker (marker)}
            <button class="marker" aria-pressed={editor.style[part] === marker} onclick={() => editor.setStyle(part, marker)}>{marker}</button>
          {/each}
        </div>
      </div>
    {/each}
  </div>
  <p class="label" id="width">Format code to fit</p>
  <div class="choices" role="group" aria-labelledby="width">
    {#each WIDTHS as width (width)}
      <button class="marker" aria-pressed={editor.width === width} onclick={() => (editor.width = width)}>{width}</button>
    {/each}
  </div>
  <p class="note">Characters a line. 60 fits a phone without scrolling sideways.</p>
</section>
<section aria-labelledby="appearance">
  <h2 id="appearance" class="section">Appearance</h2>
  <div class="choices" role="group" aria-labelledby="appearance">
    {#each CHOICES as [value, label] (value)}
      <button aria-pressed={scheme === value} data-scheme-choice={value} onclick={() => choose(value)}>{label}</button>
    {/each}
  </div>
  <p class="label" id="main-number">Each deck's ring shows</p>
  <div class="choices" role="group" aria-labelledby="main-number">
    {#each [["cards", "Cards to do"], ["minutes", "Minutes"]] as const as [value, label] (value)}
      <button aria-pressed={home.main === value} data-main-number={value} onclick={() => (home.main = value)}>{label}</button>
    {/each}
  </div>
  <p class="note">What's left today, in the ring on Home.</p>
</section>
<section aria-labelledby="motion">
  <h2 id="motion" class="section">Motion</h2>
  <button class="toggle" aria-pressed={motion.own} data-reduce-motion onclick={() => (motion.own = !motion.own)}>Reduce motion</button>
  <p class="note">Also on whenever this device asks for less motion.</p>
</section>
{#if library.core.capabilities.sync}
<section aria-labelledby="sync-and-backups">
  <h2 id="sync-and-backups" class="section">Sync and backups</h2>
  <div class="links">
    <button class="link" data-page-link="sync" onclick={(e) => router.open("you", "sync", {}, e.currentTarget)}>
      <span class="sync"><b>Sync and backups</b><small data-sync-summary>{syncLine}</small></span><Icon name="chevron" />
    </button>
  </div>
</section>
{/if}
<section aria-labelledby="about">
  <h2 id="about" class="section">About</h2>
  <p data-version>Kata {__KATA_VERSION__}</p>
  {#if library.core.startAgain}
    {#if kept === false}
      <p class="note" data-keeps-progress="no">This browser won't let the demo keep anything, so what you do here goes when you close the tab.</p>
    {:else if kept}
      <p class="note" data-keeps-progress="yes">This demo keeps what you do in this browser only. Safari may clear it after 7 days without a visit.</p>
    {/if}
    <StartAgain startAgain={() => library.core.startAgain?.() ?? Promise.resolve()} />
  {/if}
  <p class="note">Free software under the GNU Affero General Public License, version 3 or later. Your library is kept on your devices, and exports to an open format any program can read.</p>
</section>

<style>
  .section {
    margin: 0 0 0.5rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .label {
    margin: 1rem 0 0.375rem;
    font-size: 0.875rem;
    font-weight: 600;
  }

  .label:first-of-type {
    margin-top: 0;
  }

  .modes {
    display: grid;
    gap: 0.375rem;
  }

  /* The Mac's sidebar foot holds these. */
  :global(.wide) .library {
    display: none;
  }

  .links {
    display: grid;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    overflow: hidden;
  }

  .link {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 3rem;
    padding: 0 0.875rem 0 1rem;
    border: 0;
    background: none;
    box-shadow: inset 0 -1px 0 var(--rule);
    color: var(--ink);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }

  .link:last-child {
    box-shadow: none;
  }

  .link span {
    display: inline-flex;
    align-items: center;
    gap: 0.625rem;
  }

  .link b {
    font-weight: 500;
  }

  .link .sync {
    display: grid;
    gap: 0.125rem;
    padding: 0.5rem 0;
  }

  .link small {
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .mode {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.25rem 0.75rem;
    max-width: 30rem;
    font-size: 0.875rem;
  }

  .toggles {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  section + section {
    margin-top: 1.5rem;
  }

  .note {
    margin: 0.375rem 0 0;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .more {
    margin-top: 1rem;
  }

  .more summary {
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: pointer;
  }

  .toggle {
    background: var(--sunk);
  }

  .day {
    min-width: 2.75rem;
    padding: 0 0.625rem;
  }

  .holidays {
    display: grid;
    gap: 0.25rem;
    max-width: 30rem;
    margin: 0 0 0.5rem;
    padding: 0;
    list-style: none;
    font-size: 0.875rem;
  }

  .holidays li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .remove {
    min-height: 2rem;
    padding: 0 0.75rem;
    color: var(--ink);
  }

  .add-holiday {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 0.5rem 0.75rem;
    font-size: 0.875rem;
  }

  .add-holiday label {
    display: grid;
    gap: 0.25rem;
    color: var(--muted);
    font-weight: 600;
  }

  .add-holiday input {
    min-height: 2.25rem;
    padding: 0 0.5rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  .add-holiday .toggle {
    color: var(--ink);
  }

  .marker {
    min-width: 2.75rem;
    font-family: var(--font-mono);
  }

  .choices {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    padding: 0.25rem;
    border-radius: 999px;
    background: var(--sunk);
    width: fit-content;
    max-width: 100%;
  }

  button {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
  }

  button[aria-pressed="true"] {
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
  }
</style>
