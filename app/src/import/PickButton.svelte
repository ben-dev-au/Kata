<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What is chosen, on a button that opens a menu to change it. -->
<script lang="ts">
  import Icon from "../nav/Icon.svelte";

  interface Props {
    words: string;
    label: string;
    name: string;
    /** Something has to be chosen. */
    wanted?: boolean;
    /** The heading of what follows it. */
    large?: boolean;
    onpress: (button: HTMLElement) => void;
  }

  const { words, label, name, wanted = false, large = false, onpress }: Props = $props();
</script>

<button type="button" class:wanted class:large aria-haspopup="dialog" aria-label="{label}: {words}" data-pick={name} onclick={(e) => onpress(e.currentTarget)}><span dir="auto">{words}</span><Icon name="chevron" /></button>

<style>
  button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
    width: min(15rem, 62%);
    min-height: 2.375rem;
    padding: 0 0.5rem 0 0.75rem;
    border: 0;
    border-radius: 8px;
    background: var(--sunk);
    text-align: start;
    cursor: pointer;
  }

  button:hover {
    background: var(--select);
  }

  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  button :global(.icon) {
    flex: none;
    width: 1rem;
    height: 1rem;
    color: var(--muted);
    transform: rotate(90deg);
  }

  .wanted {
    font-weight: 700;
  }

  .large {
    justify-self: start;
    width: auto;
    max-width: 100%;
    min-height: 3rem;
    padding: 0 0.875rem 0 1rem;
    background: var(--surface);
    box-shadow: var(--shadow);
    font-size: 1.375rem;
    font-weight: 700;
  }

  :global(.app:not(.wide)) button {
    min-height: 2.75rem;
  }

  :global(.app:not(.wide)) .large {
    width: 100%;
    min-height: 3rem;
  }
</style>
