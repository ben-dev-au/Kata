<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings › Daily time: how much is asked each day, holidays, and how a
     day is shared out before a learn-by date. These sync with the library. -->
<script lang="ts">
  import { pageIfAny, useApp } from "../nav/context";
  import PageHead from "../pages/PageHead.svelte";
  import Choices from "./Choices.svelte";
  import Holidays from "./Holidays.svelte";
  import Panel from "./Panel.svelte";
  import Setting from "./Setting.svelte";
  import { CURRENT_DAYS, CURRENT_SHARE, DAILY_MINUTES, EARLY_DAYS, FINAL_CARDS, FINAL_DAYS, NEAR_DAYS, NEW_PER_DAY, WEEKDAYS, type NumberChoice } from "./time";
  import type { NumberSetting } from "./workload.svelte";

  const { workload: time } = useApp();
  const LIMITS: readonly (readonly [number | null, string])[] = [[null, "No limit"], ...DAILY_MINUTES.map((m) => [m, String(m)] as const)];
  let readFailed = $state(false);
  const page = pageIfAny();
  void time.open(page?.top).catch(() => (readFailed = true));
  $effect(() => {
    if (time.workload && time.problem && page?.top !== false) time.showing("problem");
  });
</script>

{#snippet numbers(name: string, key: NumberSetting, choices: readonly NumberChoice[], note: string)}
  <Setting {name} {note} long>
    {#snippet children(named)}<Choices {...named} {choices} isOn={(n) => time.workload?.[key] === n} onchoose={(n) => void time.setNumber(key, n)} data-setting={key} />{/snippet}
  </Setting>
{/snippet}

<PageHead title="Daily time" sub="How much Kata asks of you, and when." back />
{#if readFailed}
  <p role="alert">Your daily time couldn't be read.</p>
{:else if time.workload}
  {@const w = time.workload}
  {#if time.problem}<p class="problem" role="alert" data-setting-problem>{time.problem}</p>{/if}
  <Panel title="Each day">
    <Setting name="Time limit" note={w.dailyMinutes === null ? "Everything due is ready each day." : "Minutes a day. Cards beyond that wait and come back over the next few days."} long>
      {#snippet children(named)}<Choices {...named} choices={LIMITS} isOn={(m) => w.dailyMinutes === m} onchoose={(m) => void time.setDailyMinutes(m)} data-setting="dailyMinutes" />{/snippet}
    </Setting>
    {@render numbers("New cards a day", "newPerDay", NEW_PER_DAY, "With no time limit. With one, your minutes set how many.")}
    <Setting name="Easy days" note="Half your time limit on these days." long>
      {#snippet children(named)}<Choices {...named} choices={WEEKDAYS} isOn={(day) => w.easyDays.includes(day)} onchoose={(day) => void time.toggleEasyDay(day)} data-setting="easyDays" />{/snippet}
    </Setting>
  </Panel>
  <Panel title="Holidays">
    <Holidays {time} holidays={w.holidays} />
    {@render numbers("Study early", "earlyDays", EARLY_DAYS, "Home offers the cards that fall due while you're away.")}
  </Panel>
  <details>
    <summary>More about how a day is shared</summary>
    <Panel title="Current topics">
      {@render numbers("Share of your day", "currentShare", CURRENT_SHARE, "Of your time limit, for cards added lately and decks with a learn-by date coming. Older cards get the rest.")}
      {@render numbers("Cards count as current for", "currentDays", CURRENT_DAYS, "Days after a card is added.")}
    </Panel>
    <Panel title="Before a learn-by date">
      {@render numbers("Current topics come first", "nearDays", NEAR_DAYS, "From this long before the date. They get three quarters of the day, while the deck has new cards to learn.")}
      {@render numbers("Last days kept for review", "finalDays", FINAL_DAYS, "With a time limit, the deck's new cards are spread over the days before them.")}
      <Setting name="In those last days" note="Besides what's due, the cards you're least likely to remember come first." long>
        {#snippet children(named)}<Choices {...named} choices={FINAL_CARDS} isOn={(c) => w.finalCards === c} onchoose={(c) => void time.setFinalCards(c)} data-setting="finalCards" />{/snippet}
      </Setting>
    </Panel>
  </details>
{/if}

<style>
  /* Stays in view: the setting it is about may be far down the page. */
  .problem {
    position: sticky;
    top: calc(env(safe-area-inset-top) + 0.5rem);
    z-index: 1;
    margin: 0 0 var(--space-head);
    padding: 0.75rem var(--space-pad);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow), 0 0 0 1px var(--line), inset 0.25rem 0 0 var(--danger);
    font-weight: 600;
  }

  details {
    margin-top: var(--space-part);
  }

  summary {
    min-height: 2.75rem;
    width: fit-content;
    align-content: center;
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
  }

  details :global(.group:first-of-type) {
    margin-top: 0.5rem;
  }
</style>
