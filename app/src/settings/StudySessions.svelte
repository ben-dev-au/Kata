<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings › Study sessions: answering, and how many cards a session asks. -->
<script lang="ts">
  import type { StudyMode } from "../core/api";
  import { useApp } from "../nav/context";
  import PageHead from "../pages/PageHead.svelte";
  import { CARD_CHOICES } from "../review/settings.svelte";
  import Choices from "./Choices.svelte";
  import Panel from "./Panel.svelte";
  import Setting from "./Setting.svelte";
  import Switch from "./Switch.svelte";

  const { study } = useApp();
  const BUTTONS = [
    [2, "Two"],
    [4, "Four"],
  ] as const;
  const COUNTS = CARD_CHOICES.map((count) => [count, count === null ? "All" : String(count)] as const);
  /** Each mode as "Cards per session" names it. */
  const MODES: readonly [StudyMode, string][] = [
    ["flip", "Review due"],
    ["typed", "Typed answer"],
    ["multiple_choice", "Multiple choice"],
    ["match", "Match"],
    ["cram", "Cram"],
  ];
</script>

<PageHead title="Study sessions" sub="How a session runs, whichever way you study." back />
<Panel title="Answering">
  <Setting name="Grading buttons" note="Again and Good, or Again, Hard, Good and Easy.">
    {#snippet children(named)}<Choices {...named} choices={BUTTONS} isOn={(n) => study.buttons === n} onchoose={(n) => (study.buttons = n)} />{/snippet}
  </Setting>
  <Setting name="Accents count" note="In typed answers, café and cafe differ.">
    {#snippet children(named)}<Switch {...named} on={study.accents === "count"} onswitch={(on) => (study.accents = on ? "count" : "ignore")} data-accents />{/snippet}
  </Setting>
  <Setting name="Retry a wrong typed answer">
    {#snippet children(named)}<Switch {...named} on={study.retry} onswitch={(on) => (study.retry = on)} data-retry />{/snippet}
  </Setting>
</Panel>
<Panel title="Cards per session">
  {#each MODES as [mode, name] (mode)}
    <Setting {name}>
      {#snippet children(named)}<Choices {...named} choices={COUNTS} isOn={(count) => study.cards[mode] === count} onchoose={(count) => study.setCards(mode, count)} />{/snippet}
    </Setting>
  {/each}
</Panel>
