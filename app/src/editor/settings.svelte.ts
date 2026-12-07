// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's settings on this device: Source mode (every Markdown mark
// shown, no live preview), the Markdown markers the buttons and shortcuts
// insert, and how wide Format makes code. Every style renders the same, so cards from anywhere
// still work.
import { readSetting, writeSetting } from "../settings/stored";
import { markdownStyle, STYLE_KEY, type MarkdownStyle } from "./commands";
import { DEFAULT_WIDTH, type Width } from "./formatters/types";

export const SOURCE_KEY = "kata.editor.source";
export const WIDTH_KEY = "kata.editor.width";
export const WIDTHS: readonly Width[] = [60, 80, 100];

function storedWidth(): Width {
  const stored = Number(readSetting(WIDTH_KEY));
  return WIDTHS.find((w) => w === stored) ?? DEFAULT_WIDTH;
}

export class EditorSettings {
  #source = $state(readSetting(SOURCE_KEY) === "true");
  #style = $state<MarkdownStyle>(markdownStyle());
  #width = $state<Width>(storedWidth());

  /** The line width Format makes code fit. */
  get width(): Width {
    return this.#width;
  }

  set width(width: Width) {
    this.#width = width;
    writeSetting(WIDTH_KEY, String(width));
  }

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
