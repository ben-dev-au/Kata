<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A row's tags: add one to every card in it, or untick those to leave out. -->
<script lang="ts">
  import { flushSync } from "svelte";
  import { MAX_TAG, type ImportPlan, type RowTag } from "../core/api";
  import { typedTags } from "../editor/tags";
  import { lowerText } from "../core/sort-key";
  import Ticks from "../list/Ticks.svelte";
  import { addTag, tickTag } from "./choices";
  import type { ImportFlow } from "./flow.svelte";
  import { Latest } from "./latest";
  import type { OpenMenu } from "./menu";

  const { flow, plan, menu }: { flow: ImportFlow; plan: ImportPlan; menu: OpenMenu } = $props();
  let tags = $state.raw<readonly RowTag[] | null>(null);
  let failed = $state(false);
  /** The plan the tags shown are of. */
  let readFor = $state.raw(0);
  let typed = $state("");
  let tooLong = $state(false);
  let form: HTMLFormElement;
  const latest = new Latest();
  const byName = $derived(new Map(tags?.map((t) => [t.name, t])));
  const lines = $derived(tags?.map((t) => ({ id: t.name, name: t.name })) ?? []);

  $effect(() => {
    const { version } = plan;
    latest.run(
      flow.tags(menu.ref),
      (found) => {
        const inside = form.closest("dialog")?.contains(document.activeElement);
        tags = found;
        readFor = version;
        failed = false;
        flushSync();
        // The line in focus may have gone with its tag; the heading doesn't bring up a keyboard.
        if (inside === true && document.activeElement === document.body) form.closest("dialog")?.querySelector("h3")?.focus();
      },
      () => (failed = true),
    );
    return () => latest.cancel();
  });

  function add(event: SubmitEvent) {
    event.preventDefault();
    const taken = typedTags(typed);
    tooLong = taken.tooLong.length > 0;
    typed = taken.tooLong.join(" ");
    if (taken.tags.length === 0) return;
    // One the file has already, in whatever case, is that tag.
    const known = new Map(tags?.map((t) => [lowerText(t.name), t.name]));
    void flow.choose((choices) => taken.tags.reduce((all, tag) => addTag(all, menu.ref, known.get(lowerText(tag)) ?? tag), choices));
  }
</script>

<form bind:this={form} onsubmit={add}>
  <input bind:value={typed} placeholder="Add a tag" aria-label="Add a tag" autocomplete="off" autocapitalize="none" spellcheck="false" enterkeyhint="done" data-add-tag />
  <button type="submit">Add</button>
</form>
{#if tooLong}<p class="note" role="alert">A tag is at most {MAX_TAG} characters.</p>{/if}
{#if failed}
  <p class="note" role="alert">Kata couldn't read these tags. Close this and try again.</p>
{:else if tags?.length === 0}
  <p class="note">No tags yet.</p>
{:else if tags}
  <p class="group">Untick any to leave out.</p>
  <Ticks {lines} waiting={flow.planning || readFor !== plan.version} find="Find a tag" isOn={(t) => byName.get(t)?.tick === "on"} isPart={(t) => byName.get(t)?.tick === "some"} ontick={(t, on) => void flow.choose((choices) => tickTag(choices, menu.ref, t, on))}>
    {#snippet note(t)}
      {@const added = byName.get(t)?.added}
      {#if added}<small>{added === "here" ? "Added here" : "Added above"}</small>{/if}
    {/snippet}
  </Ticks>
{/if}

<style>
  small {
    flex: none;
    margin-inline-start: auto;
    color: var(--muted);
    font-size: 0.75rem;
  }
</style>
