<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Said in place of what couldn't be read, with a way to read it again. -->
<script lang="ts">
  const { words, onagain }: { words: string; onagain: () => void } = $props();
</script>

<p role="alert">{words} <button type="button" onclick={onagain} data-read-again>Try again</button></p>

<style>
  p {
    margin: 0;
    line-height: 1.45;
  }

  button {
    min-height: 2.75rem;
    padding: 0 0.25rem;
    border: 0;
    background: none;
    text-decoration: underline;
    text-underline-offset: 0.15em;
    cursor: pointer;
  }
</style>
