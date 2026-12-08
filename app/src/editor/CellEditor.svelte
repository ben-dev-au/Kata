<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- The one cell of the Many cards table being edited: made when the cell is
     entered, with the cursor at its end, and gone when it is left. -->
<script lang="ts">
  import { untrack } from "svelte";
  import { MAX_FIELD_BYTES } from "../core/api";
  import { createField, type FieldHandle } from "./field";
  import type { FieldHooks } from "./hooks";

  interface Props {
    value: string;
    label: string;
    live: boolean;
    hooks: FieldHooks;
    onchange: (text: string) => void;
    onready: (field: FieldHandle) => void;
    onrefused: () => void;
  }

  const { value, label, live, hooks, onchange, onready, onrefused }: Props = $props();
  let host: HTMLDivElement;
  let field = $state.raw<FieldHandle>();

  $effect(() => {
    const made = untrack(() =>
      createField({ parent: host, doc: value, label, limitBytes: MAX_FIELD_BYTES, hooks, onChange: (text) => onchange(text), onRefused: () => onrefused() }),
    );
    // Phone keyboards show Next: Enter goes down the column.
    made.view.contentDOM.setAttribute("enterkeyhint", "next");
    made.view.dispatch({ selection: { anchor: made.view.state.doc.length } });
    made.focus();
    field = made;
    untrack(() => onready(made));
    return () => made.destroy();
  });

  $effect(() => {
    field?.setLive(live);
  });

  $effect(() => {
    field?.setHooks(hooks);
  });
</script>

<div class="host" bind:this={host}></div>
