<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings on a phone or in a narrow window: every topic, and how each is
     set now. With room, the list stands beside the page open (StackPage). -->
<script lang="ts">
  import { KEPT_DAYS, type Connections, type Workload } from "../core/api";
  import BackTo from "../nav/BackTo.svelte";
  import { useApp } from "../nav/context";
  import { nameOf } from "../nav/page-names";
  import type { SettingsPageName } from "../nav/settings-pages";
  import SettingsList from "../settings/SettingsList.svelte";
  import { SCHEMES, appliedScheme } from "../styles/scheme";
  import PageHead from "./PageHead.svelte";

  const { router, library, study, editor } = useApp();
  let read = $state<Partial<Record<SettingsPageName, string>>>({});

  function dailyTime({ dailyMinutes, newPerDay }: Workload): string {
    return dailyMinutes === null ? `No limit, ${String(newPerDay)} new a day` : `${String(dailyMinutes)} minutes a day`;
  }

  function connections(now: Connections | null): string {
    if (now === null) return "On a Mac";
    if (!now.on) return "Off";
    return now.state === "listening" ? "On" : now.state === "off" ? "Paused" : "On, but not working";
  }

  function archived(count: number): string {
    return count === 0 ? "Nothing archived" : `${count.toLocaleString("en-AU")} archived`;
  }

  /** The latest read: one that answers after it has nothing new to say. */
  let latest = 0;

  /** Read when the list comes on screen, so a change made on a page shows on the way back. A line that can't be read stays empty. */
  $effect(() => {
    void library.changes;
    if (router.current.page !== "settings") return;
    const { core } = library;
    const mine = (latest += 1);
    const set = (page: SettingsPageName, words: string) => {
      if (mine === latest) read = { ...read, [page]: words };
    };
    const say = <T,>(page: SettingsPageName, found: Promise<T>, words: (value: T) => string) =>
      void found.then(
        (value) => set(page, words(value)),
        () => set(page, ""),
      );
    say("daily-time", core.workload(), dailyTime);
    say("archived", core.archived(), (list) => archived(list.length));
    if (core.capabilities.sync) say("sync", core.syncStatus(), (status) => status.line);
    if (core.capabilities.connections) say("connections", core.connections(), connections);
  });

  const scheme = $derived.by(() => {
    void router.current;
    return new Map(SCHEMES).get(appliedScheme()) ?? "";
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
