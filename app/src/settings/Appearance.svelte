<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings › Appearance: light or dark, motion, and what Home's rings show. -->
<script lang="ts">
  import { useApp } from "../nav/context";
  import PageHead from "../pages/PageHead.svelte";
  import { SCHEMES, appliedScheme, applyScheme, saveScheme, type Scheme } from "../styles/scheme";
  import Choices from "./Choices.svelte";
  import Panel from "./Panel.svelte";
  import Setting from "./Setting.svelte";
  import Switch from "./Switch.svelte";

  const { motion, home } = useApp();
  const RINGS = [
    ["cards", "Cards due"],
    ["minutes", "Minutes"],
  ] as const;
  let scheme = $state<Scheme>(appliedScheme());

  function choose(next: Scheme) {
    scheme = next;
    applyScheme(next);
    saveScheme(next);
  }
</script>

<PageHead title="Appearance" sub="How Kata looks and moves on this device." back />
<Panel title="Look">
  <Setting name="Light or dark">
    {#snippet children(named)}<Choices {...named} choices={SCHEMES} isOn={(value) => scheme === value} onchoose={choose} data-setting="scheme" />{/snippet}
  </Setting>
  <Setting name="Reduce motion" note="Also on whenever this device asks for less motion.">
    {#snippet children(named)}<Switch {...named} on={motion.own} onswitch={(on) => (motion.own = on)} data-reduce-motion />{/snippet}
  </Setting>
</Panel>
<Panel title="Home">
  <Setting name="Each deck's ring shows" note="Minutes cover today's new cards too.">
    {#snippet children(named)}<Choices {...named} choices={RINGS} isOn={(value) => home.main === value} onchoose={(value) => (home.main = value)} data-setting="ringShows" />{/snippet}
  </Setting>
</Panel>
