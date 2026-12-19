<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The field above a list of cards that narrows it as you type. -->
<script lang="ts">
  import { MAX_SEARCH } from "../core/api";
  import Icon from "../nav/Icon.svelte";

  interface Props {
    /** What is typed. */
    text: string;
    /** Its name, also shown in it while empty. */
    label: string;
    oninput?: () => void;
    /** The input itself, to focus. */
    field?: HTMLInputElement | undefined;
  }

  let { text = $bindable(), label, oninput, field = $bindable() }: Props = $props();
</script>

<label class="search">
  <Icon name="search" />
  <input type="search" placeholder={label} aria-label={label} maxlength={MAX_SEARCH} bind:value={text} bind:this={field} oninput={() => oninput?.()} />
</label>

<style>
  .search {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 0.5rem;
    min-width: 0;
    min-height: 2.75rem;
    padding: 0 0.875rem;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--muted);
  }

  /* The pill shows the field's focus, as the base style shows every control's. */
  .search:focus-within {
    outline: 2px solid var(--ink);
    outline-offset: 2px;
  }

  input {
    flex: 1;
    min-width: 0;
    min-height: 2.625rem;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    font-size: 1rem;
  }

  input:focus-visible {
    outline: none;
  }
</style>
