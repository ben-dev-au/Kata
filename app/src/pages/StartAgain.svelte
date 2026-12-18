<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The web demo's Start again: empties the demo's library, then reloads on
     the sample decks as new. One that fails says so and leaves the page as
     it is, since whether the library was emptied isn't known. -->
<script lang="ts">
  interface Props {
    startAgain: () => Promise<void>;
    /** Told when a start again fails, since it may have emptied the library. */
    onfailed?: () => void;
  }

  const { startAgain, onfailed }: Props = $props();

  let failed = $state(false);
  let going = $state(false);

  async function go(): Promise<void> {
    failed = false;
    going = true;
    try {
      await startAgain();
    } catch {
      failed = true;
      going = false;
      onfailed?.();
      return;
    }
    location.reload();
  }
</script>

<button class="start-again" data-start-again disabled={going} onclick={() => void go()}>Start again</button>
{#if failed}
  <p class="failed" role="alert" data-start-again-failed>Kata couldn't start the demo again. Reload the page, then try again.</p>
{/if}

<style>
  .start-again {
    min-height: 2.25rem;
    padding: 0 1rem;
    border: 0;
    border-radius: 999px;
    background: var(--sunk);
    color: var(--muted);
    font-weight: 600;
    cursor: pointer;
  }

  .failed {
    margin: 0.375rem 0 0;
    color: var(--ink);
    font-size: 0.8125rem;
  }
</style>
