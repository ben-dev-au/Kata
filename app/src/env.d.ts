// SPDX-License-Identifier: AGPL-3.0-or-later
/// <reference types="vite/client" />

/** The app's version, from tauri.conf.json at build time. */
declare const __KATA_VERSION__: string;

declare module "*.svelte" {
  import type { Component } from "svelte";
  const component: Component<Record<string, unknown>>;
  export default component;
}
