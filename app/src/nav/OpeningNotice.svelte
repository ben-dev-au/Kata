<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- Says, once, what opening found of the writes kept from quitting anyway last time. -->
<script lang="ts">
  import Floating from "./Floating.svelte";
  import type { Library } from "./library.svelte";
  import { OpeningNotices, told } from "./opening.svelte";

  const { library, wide }: { library: Library; wide: boolean } = $props();
  // The library is set once by the app, for the shell's life.
  // svelte-ignore state_referenced_locally
  // What is shown was read without the kept writes still being saved: read again once they are.
  const notices = new OpeningNotices(library.core, () => void library.settle());

  $effect(() => {
    void notices.read();
  });
</script>

<!-- Always there, so what is added to it is read out. -->
<div role="status">
  {#if notices.shown.length > 0 && !library.unread}
    <Floating {wide} data-opening-notice>
      {#each notices.shown as notice, i (i)}
        {@const said = told(notice)}
        <!-- The spaces around the file are said in the words: one at a block's start would be dropped. -->
        <p>{said.file === null ? said.words : `${said.words} `}{#if said.file !== null}<code>{said.file}</code>{` ${said.after}`}{/if}</p>
      {/each}
      {#snippet action()}<button onclick={() => notices.putAway()}>OK</button>{/snippet}
    </Floating>
  {/if}
</div>

<style>
  p + p {
    margin-top: 0.5rem;
  }

  code {
    overflow-wrap: anywhere;
  }
</style>
