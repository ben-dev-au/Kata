<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings on a phone: every topic, and how each is set now. A Mac shows
     the list beside the page open instead (StackPage). -->
<script lang="ts">
  import { KEPT_DAYS, type Connections, type Workload } from "../core/api";
  import BackTo from "../nav/BackTo.svelte";
  import { useApp } from "../nav/context";
  import { nameOf } from "../nav/page-names";
  import type { SettingsPageName } from "../nav/settings-pages";
  import SettingsList from "../settings/SettingsList.svelte";
  import { SCHEMES, savedScheme } from "../styles/scheme";
  import PageHead from "./PageHead.svelte";

  const { router, library, study, editor } = useApp();
  let read = $state<Partial<Record<SettingsPageName, string>>>({});

  function dailyTime({ dailyMinutes, newPerDay }: Workload): string {
    return dailyMinutes === null ? `No limit, ${String(newPerDay)} new a day` : `${String(dailyMinutes)} minutes a day`;
  }

  function connections(now: Connections | null): string {
    return now === null ? "On a Mac" : now.on ? "On" : "Off";
  }

  function archived(count: number): string {
    return count === 0 ? "Nothing archived" : `${count.toLocaleString("en-AU")} archived`;
  }

  /** Read when the list comes on screen, so a change made on a page shows on the way back. A line that can't be read stays empty. */
  $effect(() => {
    void library.changes;
    if (router.current.page !== "settings") return;
    const { core } = library;
    const say = <T,>(page: SettingsPageName, found: Promise<T>, words: (value: T) => string) =>
      void found.then(
        (value) => (read = { ...read, [page]: words(value) }),
        () => (read = { ...read, [page]: "" }),
      );
    say("daily-time", core.workload(), dailyTime);
    say("archived", core.archived(), (list) => archived(list.length));
    if (core.capabilities.sync) say("sync", core.syncStatus(), (status) => status.line);
    if (core.capabilities.connections) say("connections", core.connections(), connections);
  });

  const scheme = $derived.by(() => {
    void router.current;
    return new Map(SCHEMES).get(savedScheme()) ?? "";
  });
  const now = $derived({
    ...read,
    "study-sessions": `${study.buttons === 2 ? "Two" : "Four"} grading buttons`,
    "editor-settings": `Code fits ${String(editor.width)} characters`,
    appearance: scheme,
    about: `Kata ${__KATA_VERSION__}`,
    import: "From Anki or a file",
    deleted: `Kept for ${String(KEPT_DAYS)} days`,
  });
</script>

{#if router.previous}<BackTo name={nameOf(router.previous, library)} onback={() => router.returnToPrevious()} />{/if}
<PageHead title="Settings" />
<SettingsList {now} />
