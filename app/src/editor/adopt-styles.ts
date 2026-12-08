// SPDX-License-Identifier: AGPL-3.0-or-later
// CodeMirror adds its rules (layout, caret, selection, white-space) in a
// <style> tag, which the app's content policy refuses (style-src 'self').
// A constructed stylesheet is allowed, so copy the rules into one and keep
// the copy current as CodeMirror adds more. Without them a contenteditable
// turns typed spaces into no-break spaces.

/** CodeMirror's generated class names start with this character. */
const GENERATED = ".ͼ";

const followed = new WeakSet<Document>();

function editorsTag(doc: Document): HTMLStyleElement | undefined {
  return [...doc.head.querySelectorAll("style")].find((tag) => tag.textContent.includes(GENERATED));
}

/** Call after an editor is made in `doc`; later calls do nothing. */
export function followEditorStyles(doc: Document): void {
  if (followed.has(doc)) {
    return;
  }
  const tag = editorsTag(doc);
  if (!tag) {
    return;
  }
  followed.add(doc);
  const sheet = new CSSStyleSheet();
  const copy = () => {
    sheet.replaceSync(tag.textContent);
  };
  copy();
  doc.adoptedStyleSheets = [...doc.adoptedStyleSheets, sheet];
  new MutationObserver(copy).observe(tag, { childList: true, characterData: true, subtree: true });
}
