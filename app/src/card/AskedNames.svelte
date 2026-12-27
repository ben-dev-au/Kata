<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The answer to a picture card's question, in words: what the part asked
     is called. -->
<script lang="ts">
  import { namesAsked } from "./shown-picture";

  /** `html`: the card's front. `asked`: the question's number. Nothing shows for a card with no picture. */
  const { html, asked }: { html: string; asked: number | null } = $props();
  const names = $derived(asked === null ? null : namesAsked(html, asked));
</script>

{#if names}<p class="names" data-asked-names dir="auto">{names.join(", ") || "Shown on the picture"}</p>{/if}

<style>
  .names {
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
