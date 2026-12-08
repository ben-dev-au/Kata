// SPDX-License-Identifier: AGPL-3.0-or-later
// Code takes the ten colours `kata-render` gives a card's code (its
// `TokenClass`), so a card reads the same in the editor and in review.
// Markdown's own marks take the editor's classes.
import { tagHighlighter, tags as t } from "@lezer/highlight";

export const tokenColours = tagHighlighter([
  { tag: [t.keyword, t.controlKeyword, t.definitionKeyword, t.moduleKeyword, t.operatorKeyword, t.modifier, t.self, t.bool, t.null, t.atom], class: "tok-keyword" },
  { tag: [t.string, t.special(t.string), t.character, t.regexp, t.escape, t.attributeValue], class: "tok-string" },
  { tag: [t.number, t.integer, t.float], class: "tok-number" },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.macroName, t.function(t.definition(t.variableName))], class: "tok-function" },
  { tag: [t.typeName, t.className, t.namespace, t.standard(t.typeName)], class: "tok-type" },
  { tag: [t.variableName, t.definition(t.variableName)], class: "tok-variable" },
  { tag: [t.propertyName, t.attributeName], class: "tok-property" },
  { tag: [t.tagName, t.angleBracket], class: "tok-tag" },
  { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], class: "tok-comment" },
  { tag: [t.punctuation, t.bracket, t.separator], class: "tok-punctuation" },
  { tag: t.heading, class: "kata-editor-heading-text" },
  { tag: t.emphasis, class: "kata-editor-em" },
  { tag: t.strong, class: "kata-editor-strong" },
  { tag: t.strikethrough, class: "kata-editor-strike" },
  { tag: [t.link, t.url], class: "kata-editor-url" },
  { tag: t.processingInstruction, class: "kata-editor-mark" },
  { tag: t.quote, class: "kata-editor-quote-text" },
]);
