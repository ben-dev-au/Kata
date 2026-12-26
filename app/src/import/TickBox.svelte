<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- A row's box: whether its cards come in. It shows what the plan says, so
     a press that comes to nothing is put back. -->
<script lang="ts">
  import type { Tick } from "../core/api";

  interface Props {
    tick: Tick;
    label: string;
    disabled?: boolean;
    /** Changes with each plan, and when one stops being made. */
    settled: unknown;
    ontick: (on: boolean) => void;
  }

  const { tick, label, disabled = false, settled, ontick }: Props = $props();
  let box: HTMLInputElement;

  $effect(() => {
    void settled;
    box.checked = tick === "on";
    box.indeterminate = tick === "some";
  });
</script>

<label class="around">
  <input bind:this={box} class="tick-box" type="checkbox" aria-label={label} {disabled} data-tick-row onchange={(e) => ontick(e.currentTarget.checked)} />
</label>

<style>
  /* Room for a finger round the box, without moving what's beside it. */
  .around {
    display: grid;
    flex: none;
    place-content: center;
    width: 2.25rem;
    min-height: 2.75rem;
    margin-inline: -0.5625rem;
    cursor: pointer;
  }

  .tick-box:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
