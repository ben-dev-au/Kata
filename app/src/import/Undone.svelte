<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What was just settled, with the way back. -->
<script lang="ts">
  const { words, onundo }: { words: string; onundo: () => void } = $props();
</script>

<div role="status" data-settled><span dir="auto">{words}</span><button type="button" onclick={onundo} data-undo>Undo</button></div>

<style>
  div {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-width: 0;
  }

  span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  button {
    flex: none;
    min-height: 2.75rem;
    padding: 0 0.5rem;
    border: 0;
    background: none;
    color: inherit;
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }
</style>
