// SPDX-License-Identifier: AGPL-3.0-or-later
// What a field asks of the screen that owns it: where Tab and Esc go, what
// Cmd+Enter saves, and card-wide facts such as the next cloze number.
import { Facet } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

export interface FieldHooks {
  /** Esc with nothing selected; when left out, the field leaves to its outline. */
  escape?(view: EditorView): boolean;
  /** Tab (1) or Shift+Tab (-1) outside code and lists: whether it moved on. */
  tab?(view: EditorView, direction: 1 | -1): boolean;
  /** Cmd+Enter. */
  save?(): boolean;
  /** The number a new cloze takes across the whole card; when left out, this field's own. */
  nextCloze?(same: boolean): number;
  /** The language a new code block starts in (the deck's). */
  defaultLanguage?(): string;
  /** Format the code block at `blockFrom` (its button, or Shift+Alt+F in it). */
  format?(view: EditorView, blockFrom: number): void;
  /** The code block's language button, pressed. */
  languageMenu?(view: EditorView, blockFrom: number, button: HTMLElement): void;
  /** Enter outside code: whether it was taken (a table moves down instead). */
  enter?(view: EditorView): boolean;
  /** Text about to be pasted: whether it was taken. */
  paste?(view: EditorView, text: string): boolean;
  /** Files pasted or dropped in (images); whether it took them. Text never comes this way. */
  files?(view: EditorView, files: File[]): boolean;
  /** The cursor moved, the text changed or focus came or went: the phone tool row follows. */
  cursor?(view: EditorView): void;
}

export const fieldHooks = Facet.define<FieldHooks, FieldHooks>({ combine: (values) => values[0] ?? {} });
