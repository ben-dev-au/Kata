<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings › Editor: how cards look while you write them, and the Markdown it writes. -->
<script lang="ts">
  import { WIDTHS } from "../editor/settings.svelte";
  import { useApp } from "../nav/context";
  import PageHead from "../pages/PageHead.svelte";
  import Choices from "./Choices.svelte";
  import Panel from "./Panel.svelte";
  import Setting from "./Setting.svelte";
  import Switch from "./Switch.svelte";

  const { editor } = useApp();
  /** The Markdown markers each button and shortcut can insert; every one renders the same. */
  const STYLES = [
    ["bold", "Bold", ["**", "__"]],
    ["italic", "Italic", ["*", "_"]],
    ["bullet", "List bullet", ["-", "*", "+"]],
  ] as const;
  const FITS = WIDTHS.map((width) => [width, String(width)] as const);
</script>

<PageHead title="Editor" sub="How cards look while you write them." back />
<Panel title="Writing">
  <Setting name="Source mode" note="Shows every Markdown mark as typed, instead of hiding them away from the cursor.">
    {#snippet children(named)}<Switch {...named} on={editor.source} onswitch={(on) => (editor.source = on)} data-source-mode />{/snippet}
  </Setting>
  <Setting name="Format code to fit" note="Characters a line. 60 fits a phone without scrolling sideways.">
    {#snippet children(named)}<Choices {...named} mono choices={FITS} isOn={(width) => editor.width === width} onchoose={(width) => (editor.width = width)} />{/snippet}
  </Setting>
</Panel>
<Panel title="Markdown the buttons write">
  {#each STYLES as [part, name, markers] (part)}
    <Setting {name}>
      {#snippet children(named)}<Choices {...named} mono choices={markers.map((marker) => [marker, marker] as const)} isOn={(marker) => editor.style[part] === marker} onchoose={(marker) => editor.setStyle(part, marker)} />{/snippet}
    </Setting>
  {/each}
</Panel>
