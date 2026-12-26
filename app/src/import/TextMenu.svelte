<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- How a row's text is read: as the Markdown typed in it, or as it stands. -->
<script lang="ts">
  import type { ImportPlan, TextAs } from "../core/api";
  import { rowAt, set } from "./choices";
  import type { ImportFlow } from "./flow.svelte";
  import Follow from "./Follow.svelte";
  import type { OpenMenu } from "./menu";
  import Option from "./Option.svelte";
  import { TEXT_WORDS } from "./words";

  const { flow, plan, menu, done }: { flow: ImportFlow; plan: ImportPlan; menu: OpenMenu; done: () => void } = $props();
  const now = $derived(menu.card === null ? (rowAt(plan.rows, menu.ref.path)?.text?.value ?? null) : menu.card.text);

  function pick(text: TextAs) {
    void flow.choose((choices) => set(choices, menu.ref, "text", text));
    done();
  }
</script>

<Option name="markdown" words={TEXT_WORDS.markdown} on={now === "markdown"} onpick={() => pick("markdown")} />
<p class="note">Signs typed in the text, such as <code>**bold**</code>, show as what they mean.</p>
<Option name="plain" words={TEXT_WORDS.plain} on={now === "plain"} onpick={() => pick("plain")} />
<p class="note">Those signs show just as they were typed.</p>
<Follow {flow} row={menu.ref} column="text" words={(text) => TEXT_WORDS[text]} otherwise="Back to what Kata worked out" {done} />
