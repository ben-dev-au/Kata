// SPDX-License-Identifier: AGPL-3.0-or-later
// One field of the card editor: CodeMirror with live preview, Kata's code
// colours, a size limit in UTF-8 bytes, and keys that leave the field.
import { closeBrackets } from "@codemirror/autocomplete";
import { history } from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { bracketMatching, indentOnInput, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState, StateField, type Transaction } from "@codemirror/state";
import { drawSelection, EditorView, highlightSpecialChars } from "@codemirror/view";
import { followEditorStyles } from "./adopt-styles";
import "./editor.css";
import { codeLanguages, indentUnitAt } from "./code-blocks";
import { fieldHooks, type FieldHooks } from "./hooks";
import { fieldKeys } from "./keys";
import { livePreview, setLive } from "./live-preview";
import { mathExtension } from "./maths";
import { codeInput, roomForToolRow } from "./phone-input";
import { places } from "./place";
import { tokenColours } from "./tokens";

export interface FieldOptions {
  parent: HTMLElement;
  doc: string;
  /** What a screen reader calls the field. */
  label: string;
  /** One line only (a table cell). */
  single?: boolean;
  onChange(text: string): void;
  /** The most the field takes, in UTF-8 bytes. */
  limitBytes: number;
  /** A change refused, and why: past the limit. */
  onRefused?(why: "limit"): void;
  hooks?: FieldHooks;
}

export interface FieldHandle {
  readonly view: EditorView;
  readonly text: string;
  /** The text's size in UTF-8 bytes. */
  readonly bytes: number;
  setLive(on: boolean): void;
  /** What a screen reader calls the field, as the card's type changes. */
  setLabel(label: string): void;
  setEditable(on: boolean): void;
  setHooks(hooks: FieldHooks): void;
  focus(): void;
  destroy(): void;
}

const encoder = new TextEncoder();
const utf8 = (text: string) => encoder.encode(text).length;

/** The size in bytes after `tr`, counting only what changed. */
function bytesAfter(tr: Transaction, before: number): number {
  let bytes = before;
  tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
    bytes += utf8(inserted.toString()) - utf8(tr.startState.sliceDoc(fromA, toA));
  });
  return bytes;
}

const sizeField = StateField.define<number>({
  create: (state) => utf8(state.doc.toString()),
  update: (bytes, tr) => (tr.docChanged ? bytesAfter(tr, bytes) : bytes),
});

const theme = EditorView.theme({
  "&": { background: "transparent" },
  "&.cm-focused": { outline: "none" },
  ".cm-content": { padding: "0" },
  ".cm-line": { padding: "0" },
});

export function createField(options: FieldOptions): FieldHandle {
  const { parent, limitBytes } = options;
  let label = options.label;
  let tabindexNow: "0" | "-1" = "0";
  const editable = new Compartment();
  const hooks = new Compartment();
  const attributes = new Compartment();
  const contentAttributes = (tabindex: "0" | "-1") => {
    tabindexNow = tabindex;
    return EditorView.contentAttributes.of({ "aria-label": label, "aria-multiline": options.single ? "false" : "true", tabindex });
  };

  // Leaving to the outline takes the field out of the tab order until focus moves on.
  parent.classList.add("kata-editor-field");
  parent.tabIndex = -1;
  const leave = (view: EditorView) => {
    view.dispatch({ effects: attributes.reconfigure(contentAttributes("-1")) });
    parent.focus();
  };
  const rejoin = () => {
    if (view.contentDOM.tabIndex !== 0) {
      view.dispatch({ effects: attributes.reconfigure(contentAttributes("0")) });
    }
  };
  const onOutlineKey = (event: KeyboardEvent) => {
    if (event.target === parent && event.key === "Enter") {
      event.preventDefault();
      view.focus();
    }
  };
  const onOutlineBlur = (event: FocusEvent) => {
    if (event.target === parent) {
      rejoin();
    }
  };

  const limit = EditorState.transactionFilter.of((tr) => {
    if (!tr.docChanged) {
      return tr;
    }
    if (options.single && tr.newDoc.lines > 1) {
      return [];
    }
    const before = tr.startState.field(sizeField);
    const after = bytesAfter(tr, before);
    // A field already past the limit (from another device) can still be cut down.
    if (after > limitBytes && after > before) {
      options.onRefused?.("limit");
      return [];
    }
    return tr;
  });

  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: options.doc,
      extensions: [
        editable.of(EditorView.editable.of(true)),
        hooks.of(fieldHooks.of(options.hooks ?? {})),
        attributes.of(contentAttributes("0")),
        codeInput,
        roomForToolRow,
        sizeField,
        places,
        limit,
        history(),
        drawSelection(),
        // CodeMirror shows most direction marks; these four could still reorder text unseen.
        highlightSpecialChars({ addSpecialChars: /[\u202a-\u202c\u2068]/u }),
        indentOnInput(),
        bracketMatching(),
        closeBrackets(),
        EditorView.lineWrapping,
        indentUnit.compute(["selection", "doc"], indentUnitAt),
        markdown({ base: markdownLanguage, codeLanguages, extensions: [mathExtension], addKeymap: true }),
        // Brackets close only in code: each language sets its own.
        markdownLanguage.data.of({ closeBrackets: { brackets: [] } }),
        syntaxHighlighting(tokenColours),
        livePreview,
        fieldKeys(leave),
        EditorView.domEventHandlers({
          paste: (event, target) => {
            const text = event.clipboardData?.getData("text/plain");
            // Spreadsheets add a picture of the cells copied: text with a tab or line break is the copy.
            // A file's name or an image's address alone is not, so those still paste as the image.
            const cells = text !== undefined && /[\t\n]/.test(text);
            const files = [...(event.clipboardData?.files ?? [])];
            if (!cells && files.length > 0 && target.state.facet(fieldHooks).files?.(target, files)) {
              event.preventDefault();
              return true;
            }
            if (text && target.state.facet(fieldHooks).paste?.(target, text)) {
              event.preventDefault();
              return true;
            }
            return false;
          },
          drop: (event, target) => {
            const files = [...(event.dataTransfer?.files ?? [])];
            const take = target.state.facet(fieldHooks).files;
            if (files.length === 0 || !take) {
              return false;
            }
            // In where it was dropped.
            const at = target.posAtCoords({ x: event.clientX, y: event.clientY });
            if (at !== null) {
              target.dispatch({ selection: { anchor: at } });
            }
            if (!take(target, files)) {
              return false;
            }
            event.preventDefault();
            return true;
          },
        }),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            options.onChange(update.state.doc.toString());
          }
          if (update.docChanged || update.selectionSet || update.focusChanged) {
            update.state.facet(fieldHooks).cursor?.(update.view);
          }
        }),
        theme,
      ],
    }),
  });
  followEditorStyles(view.root instanceof Document ? view.root : document);
  parent.addEventListener("keydown", onOutlineKey);
  parent.addEventListener("blur", onOutlineBlur);

  return {
    view,
    get text() {
      return view.state.doc.toString();
    },
    get bytes() {
      return view.state.field(sizeField);
    },
    setLive: (on) => {
      view.dispatch({ effects: setLive.of(on) });
    },
    setLabel: (next) => {
      if (next !== label) {
        label = next;
        view.dispatch({ effects: attributes.reconfigure(contentAttributes(tabindexNow)) });
      }
    },
    setEditable: (on) => {
      view.dispatch({ effects: editable.reconfigure(EditorView.editable.of(on)) });
    },
    setHooks: (next) => {
      view.dispatch({ effects: hooks.reconfigure(fieldHooks.of(next)) });
    },
    focus: () => {
      view.focus();
    },
    destroy: () => {
      parent.removeEventListener("keydown", onOutlineKey);
      parent.removeEventListener("blur", onOutlineBlur);
      view.destroy();
    },
  };
}
