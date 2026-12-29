<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- What one field of a note holds: its picture, small, and its words. -->
<script lang="ts">
  import { imageAddress } from "../card/media";
  import type { FieldText } from "../core/api";

  const { field, none = "", whole = false }: { field: FieldText | undefined; none?: string; /** On as many lines as it takes. */ whole?: boolean } = $props();
  const picture = $derived(field?.picture == null ? undefined : imageAddress(field.picture));
  const text = $derived(field?.text ?? "");
</script>

{#if picture !== undefined}<img src={picture} alt={text === "" ? "Its picture" : ""} loading="lazy" />{/if}
{#if text !== ""}<span class:whole dir="auto">{text}</span>{:else if picture === undefined}<span>{field?.picture != null ? "A picture" : none}</span>{/if}

<style>
  img {
    flex: none;
    max-width: 4rem;
    max-height: 1.75rem;
    margin-inline-end: 0.375rem;
    border-radius: 3px;
    background: var(--picture-paper);
    object-fit: contain;
  }

  span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .whole {
    overflow-wrap: anywhere;
    white-space: pre-line;
  }

  img:has(+ .whole) {
    max-width: 10rem;
    max-height: 6rem;
  }
</style>
