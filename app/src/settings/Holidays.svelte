<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The days nothing is asked: those set, and a form to add more. -->
<script lang="ts">
  import type { Holiday } from "../core/api";
  import Setting from "./Setting.svelte";
  import { holidayDates } from "./time";
  import type { WorkloadSettings } from "./workload.svelte";

  const { time, holidays }: { time: WorkloadSettings; holidays: readonly Holiday[] } = $props();
  let from = $state("");
  let to = $state("");
  let problem = $state("");

  async function add() {
    problem = "";
    if (from === "" || to === "") {
      problem = "Choose the first and last day.";
      return;
    }
    if (to < from) {
      problem = "A holiday ends on or after the day it starts.";
      return;
    }
    const added = { from, to };
    // Kept if it couldn't be saved, or the next holiday's dates were typed meanwhile.
    if ((await time.addHoliday(added.from, added.to)) && from === added.from && to === added.to) {
      from = "";
      to = "";
    }
  }
</script>

<Setting name="Days off" note="Nothing is asked on a holiday." long>
  {#snippet children(named)}
    {#if holidays.length > 0}
      <ul aria-labelledby={named["aria-labelledby"]}>
        {#each holidays as holiday (`${holiday.from}/${holiday.to}`)}
          {@const dates = holidayDates(holiday)}
          <li data-holiday>
            <span>{dates}</span>
            <button class="quiet" aria-label="Remove holiday {dates}" onclick={() => void time.removeHoliday(holiday)}>Remove</button>
          </li>
        {/each}
      </ul>
    {/if}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        void add();
      }}
    >
      <label>From <input type="date" bind:value={from} /></label>
      <label>To <input type="date" bind:value={to} /></label>
      <button class="quiet" type="submit">Add holiday</button>
    </form>
    {#if problem}<p role="alert" data-holiday-problem>{problem}</p>{/if}
  {/snippet}
</Setting>

<style>
  ul {
    display: grid;
    flex-basis: 100%;
    gap: 0.25rem;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 0.875rem;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  form {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 0.5rem 0.75rem;
    font-size: 0.875rem;
  }

  label {
    display: grid;
    gap: 0.25rem;
    color: var(--muted);
    font-weight: 600;
  }

  input {
    min-height: 2.25rem;
    max-width: 100%;
    padding: 0 0.5rem;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  .quiet {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }

  p {
    flex-basis: 100%;
    margin: 0;
    font-size: 0.8125rem;
  }
</style>
