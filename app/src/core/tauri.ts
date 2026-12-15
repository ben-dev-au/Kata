// SPDX-License-Identifier: AGPL-3.0-or-later
// The core inside the apps: commands by Tauri's IPC, and other apps'
// changes heard on a channel.
import { Channel, invoke } from "@tauri-apps/api/core";
import { EVERY_CAPABILITY } from "./api";
import { asCoreError, CommandCore, type Send } from "./commands";

/** Call a command, turning the core's errors into `CoreError`. */
const send: Send = async <T>(command: string, args?: Record<string, unknown> | Uint8Array, headers?: Record<string, string>): Promise<T> => {
  try {
    return await invoke<T>(command, args, headers === undefined ? undefined : { headers });
  } catch (error) {
    throw asCoreError(error);
  }
};

/** What the window hears from other apps through Connections. */
type Elsewhere = { kind: "changed" } | { kind: "browse"; query: string; card: string | null };

export class TauriCore extends CommandCore {
  /** Told when another app changes the library. */
  readonly #elsewhere = new Set<() => void>();
  readonly #browseAsked = new Set<(query: string, card: string | null) => void>();
  #watching = false;

  constructor() {
    super(send, EVERY_CAPABILITY);
  }

  override onChangedElsewhere(listener: () => void): () => void {
    this.#elsewhere.add(listener);
    this.#watch();
    return () => {
      this.#elsewhere.delete(listener);
    };
  }

  override onBrowseAsked(listener: (query: string, card: string | null) => void): () => void {
    this.#browseAsked.add(listener);
    this.#watch();
    return () => {
      this.#browseAsked.delete(listener);
    };
  }

  /** Opens the channel other apps' changes come by, once. */
  #watch(): void {
    if (this.#watching) return;
    this.#watching = true;
    // A channel opened by a command of Kata's own: the window needs no
    // permission to listen beyond Kata's commands.
    const channel = new Channel<Elsewhere>();
    channel.onmessage = (event) => {
      if (event.kind === "changed") {
        for (const told of this.#elsewhere) told();
      } else {
        for (const told of this.#browseAsked) told(event.query, event.card);
      }
    };
    this.send("watch_library", { onEvent: channel }).catch(() => {
      // Without it the window still reads again on focus; the next listener asks again.
      this.#watching = false;
    });
  }
}
