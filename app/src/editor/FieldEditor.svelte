<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- One field of a card: its label, the editor, and the size meter. The
     text given is where it starts; to show other text, the owner draws a
     new one. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { MAX_FIELD_BYTES } from "../core/api";
  import { createField, type FieldHandle } from "./field";
  import type { FieldHooks } from "./hooks";
  import SizeMeter from "./SizeMeter.svelte";

  interface Props {
    /** Which field, for tests and styles: `front`, `back`, `extra` or `choices`. */
    name: string;
    label: string;
    /** A word after the label, such as "optional". */
    aside?: string | undefined;
    value: string;
    live: boolean;
    hooks: FieldHooks;
    /** Take focus once drawn: the first field after a card is added. */
    startFocused?: boolean;
    onchange: (text: string) => void;
    onfocus: (field: FieldHandle) => void;
    onrefused: () => void;
  }

  const { name, label, aside, value, live, hooks, startFocused = false, onchange, onfocus, onrefused }: Props = $props();
  let host: HTMLDivElement;
  let field = $state.raw<FieldHandle>();
  let bytes = $state(0);

  $effect(() => {
    // Made once, from the text and label it starts with; the label follows the card type after.
    const made = untrack(() => createField({
      parent: host,
      doc: value,
      label,
      limitBytes: MAX_FIELD_BYTES,
      onChange: (text) => {
        bytes = made.bytes;
        onchange(text);
      },
      onRefused: () => onrefused(),
    }));
    bytes = made.bytes;
    field = made;
    const focusin = () => onfocus(made);
    host.addEventListener("focusin", focusin);
    if (untrack(() => startFocused)) {
      // At the end of what it starts with, to carry on writing.
      made.view.dispatch({ selection: { anchor: made.view.state.doc.length } });
      made.focus();
    }
    return () => {
      host.removeEventListener("focusin", focusin);
      made.destroy();
    };
  });

  $effect(() => {
    field?.setLive(live);
  });

  $effect(() => {
    field?.setLabel(label);
  });

  $effect(() => {
    field?.setHooks(hooks);
  });
</script>

<div class="field" data-field={name}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <span class="label" onclick={() => field?.focus()}>{label}{#if aside}<span class="aside">{aside}</span>{/if}</span>
  <div class="host" bind:this={host}></div>
  <SizeMeter {bytes} />
</div>

<style>
  .label {
    display: flex;
    gap: 0.5rem;
    align-items: baseline;
    margin-bottom: 0.25rem;
    color: var(--muted);
    font-size: 0.8125rem;
    font-weight: 600;
    cursor: text;
  }

  .field:focus-within .label {
    color: var(--ink);
  }

  .aside {
    font-weight: 400;
  }

  .host {
    min-height: 1.5em;
    font-size: 1rem;
    line-height: 1.5;
  }

  .host :global(.kata-editor-field:focus-visible) {
    border-radius: 4px;
  }
</style>
