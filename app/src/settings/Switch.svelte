<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
<!-- On or off, in words and in shape: the knob moves and the track fills. -->
<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import { appIfAny } from "../nav/context";

  interface Props extends HTMLButtonAttributes {
    on: boolean;
    onswitch: (on: boolean) => void;
  }

  const { on, onswitch, ...rest }: Props = $props();
  const motion = appIfAny()?.motion;
</script>

<button type="button" class="switch" class:still={motion?.reduced} role="switch" aria-checked={on} {...rest} onclick={() => onswitch(!on)}><span aria-hidden="true">{on ? "On" : "Off"}</span><i></i></button>

<style>
  .switch {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 0.625rem;
    min-height: 2.75rem;
    padding: 0 0.25rem;
    border: 0;
    border-radius: 999px;
    background: none;
    color: var(--muted);
    font-size: 0.875rem;
    font-weight: 600;
    cursor: pointer;
  }

  .switch:disabled {
    cursor: default;
  }

  i {
    position: relative;
    width: 2.75rem;
    height: 1.625rem;
    border-radius: 999px;
    background: var(--surface);
    box-shadow: inset 0 0 0 1.5px var(--line);
  }

  i::after {
    content: "";
    position: absolute;
    top: 0.3125rem;
    left: 0.3125rem;
    width: 1rem;
    height: 1rem;
    border-radius: 50%;
    background: var(--muted);
    transition: translate 0.15s;
  }

  .switch[aria-checked="true"] {
    color: var(--ink);
  }

  .switch[aria-checked="true"] i {
    background: var(--action);
    box-shadow: none;
  }

  .switch[aria-checked="true"] i::after {
    background: var(--action-ink);
    translate: 1.125rem;
  }

  .still i::after {
    transition: none;
  }
</style>
