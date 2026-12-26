<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One setting in a panel: its name and what it does, with its control
     beside them, or under them for one that needs the width. The control
     takes its name and note from the ids it is given. -->
<script lang="ts">
  import type { Snippet } from "svelte";

  interface Named {
    readonly "aria-labelledby": string;
    readonly "aria-describedby": string | undefined;
  }
  interface Props {
    name: string;
    note?: string;
    /** The control goes under the name, with the whole width. */
    long?: boolean;
    /** Shown under the control: a problem, say. */
    after?: Snippet;
    children: Snippet<[Named]>;
  }

  const { name, note, long = false, after, children }: Props = $props();
  const id = $props.id();
</script>

<div class="setting" class:long data-setting-row>
  <div class="words">
    <p class="name" id="{id}-name">{name}</p>
    {#if note}<p class="about" id="{id}-about">{note}</p>{/if}
  </div>
  {@render children({ "aria-labelledby": `${id}-name`, "aria-describedby": note ? `${id}-about` : undefined })}
  {@render after?.()}
</div>

<style>
  .setting {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.625rem 1rem;
    padding: 0.875rem var(--space-pad);
  }

  .setting + :global(.setting) {
    box-shadow: inset 0 1px 0 var(--rule);
  }

  .words {
    flex: 1 1 7rem;
    min-width: 0;
  }

  .long .words {
    flex-basis: 100%;
  }

  p {
    margin: 0;
  }

  .name {
    font-weight: 600;
  }

  .about {
    max-width: 34rem;
    color: var(--muted);
    font-size: 0.8125rem;
  }
</style>
