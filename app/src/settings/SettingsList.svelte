<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Settings' topics in their groups: beside the page open on a Mac, or a
     page of their own on a phone, each with how it is set now. -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";
  import { useApp } from "../nav/context";
  import { settingsGroups, type SettingsPageName } from "../nav/settings-pages";

  interface Props {
    /** The page open beside the list; none on a phone. */
    current?: SettingsPageName | null;
    /** How each topic is set, under its name on a phone; empty until read. */
    now?: Partial<Record<SettingsPageName, string>>;
  }

  const { current = null, now = {} }: Props = $props();
  const { router, library } = useApp();
  const beside = $derived(current !== null);
  /** The topic already open stays as it is, with anything half typed in it. */
  function open(page: SettingsPageName, from: HTMLElement) {
    if (page !== current) router.open("settings", page, {}, from);
  }
  const groups = $derived(settingsGroups(library.core.capabilities));
</script>

<nav class:beside aria-label="Settings">
  {#each groups as { label, pages } (label)}
    <svelte:element this={beside ? "p" : "h2"} class={beside ? "group" : "section"} data-topic-group>{label}</svelte:element>
    <div class="links">
      {#each pages as { page, label: topic, icon } (page)}
        <button class="link" class:on={current === page} data-page-link={page} aria-current={current === page ? "page" : undefined} onclick={(e) => open(page, e.currentTarget)}>
          <Icon name={icon} />
          <span class="words"><span class="topic" data-topic>{topic}</span>{#if !beside}<small data-topic-now>{now[page] ?? ""}</small>{/if}</span>
          {#if !beside}<Icon name="chevron" />{/if}
        </button>
      {/each}
    </div>
  {/each}
</nav>

<style>
  .links {
    display: grid;
  }

  .link {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    min-width: 0;
    border: 0;
    background: none;
    color: var(--ink);
    text-align: start;
    cursor: pointer;
  }

  .words {
    display: grid;
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  nav:not(.beside) .links {
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  nav:not(.beside) .link {
    min-height: 3.5rem;
    padding: 0.5rem 0.875rem 0.5rem 1rem;
  }

  nav:not(.beside) .link + .link {
    box-shadow: inset 0 1px 0 var(--rule);
  }

  nav:not(.beside) .topic {
    font-weight: 500;
  }

  nav:not(.beside) .links + .section {
    margin-top: var(--space-part);
  }

  /* A line even before it is read, so the list doesn't shift as each comes in. */
  small {
    min-height: 1.45em;
    color: var(--muted);
    font-size: 0.8125rem;
  }

  .link > :global(.icon:last-child:not(:first-child)) {
    color: var(--muted);
  }

  .group {
    margin: 1.125rem 0.75rem 0.25rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
  }

  .group:first-child {
    margin-top: 0;
  }

  .beside .link {
    min-height: 2.375rem;
    padding: 0.25rem 0.75rem;
    border-radius: 999px;
  }

  .beside .on {
    background: var(--surface);
    box-shadow: var(--shadow);
    font-weight: 600;
  }
</style>
