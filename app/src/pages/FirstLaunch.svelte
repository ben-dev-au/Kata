<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- First launch (decision 70): one question, where the cards live, then
     Home. Shown in place of the shell, only while nothing is chosen and
     the library is empty. A cancelled picker leaves the question open. -->
<script lang="ts">
  import { tick } from "svelte";
  import type { CoreApi } from "../core/api";
  import Icon, { type IconName } from "../nav/Icon.svelte";

  type Choice = "icloud" | "folder" | "device";

  interface Props {
    core: CoreApi;
    /** A choice was made and kept: on to Home. */
    onchosen: () => void;
  }

  const { core, onchosen }: Props = $props();

  const CHOICES: readonly { choice: Choice; icon: IconName; label: string; says: string }[] = [
    { choice: "icloud", icon: "cloud", label: "iCloud Drive", says: "Your Mac and iPhone keep the same cards. Kata makes its own folder there, or uses the one it finds." },
    { choice: "folder", icon: "folder", label: "Another folder…", says: "Somewhere your devices share, such as Dropbox. Kata makes its own folder there, or uses the one it finds." },
    { choice: "device", icon: "device", label: "Only on this device for now", says: "You can turn on sync later, in Settings under Sync and backups." },
  ];

  const ICLOUD_OFF = "iCloud Drive is off on this device. Turn it on in System Settings, then choose it again, or choose another folder.";
  const NOT_KEPT = "Kata couldn't keep that choice. Try again.";

  /** The choice being kept, while its call runs. */
  let busy = $state<Choice | null>(null);
  let problem = $state<string | null>(null);

  async function choose(choice: Choice, button: HTMLButtonElement) {
    if (busy !== null) return;
    busy = choice;
    problem = null;
    let kept = false;
    try {
      if (choice === "icloud") {
        const status = await core.syncIcloud();
        if (status === null) problem = ICLOUD_OFF;
        // The iPhone picks iCloud Drive in Files: closed, it names no folder.
        kept = status !== null && status.folder !== null;
      } else if (choice === "folder") {
        // Cancelled, the picker names no folder: the question stays.
        kept = (await core.syncChoose()).folder !== null;
      } else {
        await core.syncDeviceOnly();
        kept = true;
      }
    } catch {
      problem = NOT_KEPT;
    } finally {
      busy = null;
    }
    if (kept) {
      onchosen();
    } else {
      await tick();
      button.focus();
    }
  }
</script>

<main class="first" data-first-launch>
  <div class="column">
    <h1 tabindex="-1">Where should Kata keep your cards?</h1>
    <div class="choices">
      {#each CHOICES as c (c.choice)}
        <button
          type="button"
          class="choice"
          class:recommended={c.choice === "icloud"}
          data-choice={c.choice}
          disabled={busy !== null}
          aria-busy={busy === c.choice}
          onclick={(event) => void choose(c.choice, event.currentTarget)}
        >
          <span class="mark"><Icon name={c.icon} /></span>
          <span class="words">
            <b>{c.label}</b>
            {#if c.choice === "icloud"}<span class="stamp">Recommended on Apple devices</span>{/if}
            <span class="says">{c.says}</span>
          </span>
        </button>
      {/each}
    </div>
    {#if problem}<p class="problem" role="alert" data-first-problem>{problem}</p>{/if}
  </div>
</main>

<style>
  /* The shell's page margins, since this screen stands in for the shell. */
  .first {
    min-height: 100dvh;
    box-sizing: border-box;
    padding: calc(env(safe-area-inset-top) + 1.25rem) 1.125rem 1.5rem;
    background: var(--bg);
    color: var(--ink);
  }

  .column {
    max-width: 34rem;
    margin: 0 auto;
  }

  h1 {
    margin: 2rem 0 1.5rem;
    font-size: 1.75rem;
    line-height: 1.2;
  }

  h1:focus {
    outline: none;
  }

  .choices {
    display: grid;
    gap: 0.625rem;
  }

  .choice {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 0.875rem;
    align-items: start;
    padding: 1rem 1.125rem;
    border: 0;
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
    color: var(--ink);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }

  /* The recommended choice: the action's edge, so it reads without colour too. */
  .choice.recommended {
    box-shadow:
      var(--shadow),
      inset 0 0 0 2px var(--action);
  }

  .choice:disabled {
    cursor: default;
  }

  .choice:disabled:not([aria-busy="true"]) {
    opacity: 0.6;
  }

  .mark {
    display: grid;
    place-items: center;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: 50%;
    background: var(--sunk);
  }

  .words {
    display: grid;
    gap: 0.25rem;
  }

  b {
    font-size: 1.0625rem;
  }

  .stamp {
    justify-self: start;
    padding: 0.0625rem 0.5rem;
    border-radius: 999px;
    background: var(--action);
    color: var(--action-ink);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .says {
    color: var(--muted);
    line-height: 1.45;
  }

  .problem {
    margin: 1rem 0 0;
    line-height: 1.45;
  }

  @media (min-width: 760px) {
    .first {
      padding: 2.125rem 2.75rem 2.75rem;
    }

    h1 {
      margin-top: 4rem;
      font-size: 2.125rem;
    }
  }
</style>
