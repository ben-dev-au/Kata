// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's settings on this device: Source mode (every Markdown mark
// shown, no live preview), and the Markdown markers the buttons and
// shortcuts insert. Every style renders the same, so cards from anywhere
// still work.
import { readSetting, writeSetting } from "../settings/stored";
import { markdownStyle, STYLE_KEY, type MarkdownStyle } from "./commands";

export const SOURCE_KEY = "kata.editor.source";

export class EditorSettings {
  #source = $state(readSetting(SOURCE_KEY) === "true");
  #style = $state<MarkdownStyle>(markdownStyle());

  /** Show the Markdown as typed, instead of the live preview. */
  get source(): boolean {
    return this.#source;
  }

  set source(on: boolean) {
    this.#source = on;
    writeSetting(SOURCE_KEY, String(on));
  }

  get style(): Readonly<MarkdownStyle> {
    return this.#style;
  }

  setStyle<K extends keyof MarkdownStyle>(part: K, marker: MarkdownStyle[K]): void {
    this.#style = { ...this.#style, [part]: marker };
    writeSetting(STYLE_KEY, JSON.stringify(this.#style));
  }
}
