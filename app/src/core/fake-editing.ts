// SPDX-License-Identifier: AGPL-3.0-or-later
// The editor's rules for the made-up core, as the core keeps them: field
// sizes, seen stamps, images and deck code languages.
import { CoreError, MAX_FIELD_BYTES, MAX_LANGUAGE, MAX_MEDIA_BYTES, type CardEdit, type CardInput, type FieldName } from "./api";

const encoder = new TextEncoder();
/** Eight digits a field; one field fewer in an edit kept before tags were edited. */
const SEEN = /^[0-9a-f]{56}(?:[0-9a-f]{8})?$/;
const LANGUAGE = new RegExp(`^[a-z0-9+#_-]{0,${String(MAX_LANGUAGE)}}$`);

function tooLarge(field: FieldName): CoreError {
  return new CoreError({ kind: "tooLarge", field });
}

function fits(field: FieldName, texts: readonly string[] | undefined): void {
  if (texts && texts.reduce((sum, t) => sum + encoder.encode(t).length, 0) > MAX_FIELD_BYTES) {
    throw tooLarge(field);
  }
}

/** Refuse a card with a field past `MAX_FIELD_BYTES`, by the field's name. */
export function checkCard(card: CardInput): void {
  fits("front", [card.front]);
  fits("back", [card.back]);
  fits("extra", [card.extra]);
  fits("choices", card.choices);
  fits("tags", card.tags);
}

/** As `checkCard`, for the fields an edit changes. */
export function checkEdit(edit: CardEdit): void {
  fits("front", edit.front === undefined ? undefined : [edit.front]);
  fits("back", edit.back === undefined ? undefined : [edit.back]);
  fits("extra", edit.extra === undefined ? undefined : [edit.extra]);
  fits("choices", edit.choices);
  fits("tags", edit.tags);
}

/** The fields a stamp covers, in the order the core's stamp holds their clocks. */
export const STAMPED = ["deck", "kind", "front", "back", "extra", "choices", "nice", "tags"] as const;

/** The fields of a card's text, which its kind says how to read. */
const TEXT: readonly string[] = ["front", "back", "extra", "choices"];

/** Each stamped field's last change number, in `STAMPED` order. */
export type Changes = readonly number[];

/** A card no edit has changed. */
export const UNCHANGED: Changes = STAMPED.map(() => 0);

/** The stamp for each field's last change number, as long as the core's. */
export function seenOf(changes: Changes): string {
  return changes.map((n) => n.toString(16).padStart(8, "0")).join("");
}

/** Each field's change number a stamp names, or `badInput`. */
export function parsedSeen(text: string): number[] {
  if (!SEEN.test(text)) {
    throw new CoreError({ kind: "badInput", message: "not a clock reading" });
  }
  return STAMPED.map((_, i) => Number.parseInt(text.slice(i * 8, i * 8 + 8) || "0", 16));
}

/**
 * Where in a stamp the fields are whose change since a read stops an edit
 * setting `fields`, as the core's: those, and, as the kind says how the
 * text reads, the kind for any text and the text for the kind.
 */
export function metBy(fields: readonly string[]): number[] {
  const met = new Set(fields);
  if (met.has("kind")) TEXT.forEach((field) => met.add(field));
  if (fields.some((field) => TEXT.includes(field))) met.add("kind");
  return STAMPED.flatMap((field, i) => (met.has(field) ? [i] : []));
}

/** Refuse anything but a short lower-case language name, or none. */
export function checkLanguage(language: string): void {
  if (!LANGUAGE.test(language)) {
    throw new CoreError({ kind: "badInput", message: "a code language is a short lower-case name" });
  }
}

function startsWith(bytes: Uint8Array, prefix: readonly number[], at = 0): boolean {
  return bytes.length >= at + prefix.length && prefix.every((b, i) => bytes[at + i] === b);
}

const ascii = (text: string) => [...text].map((c) => c.charCodeAt(0));

const SVG = "http://www.w3.org/2000/svg";
/** What may come before a drawing's first element, then that element's prefix and attributes. */
const DRAWING =
  /^(?:[ \t\r\n]|<\?(?:(?!\?>)[^])*\?>|<!--(?:(?!-->)[^])*-->|<!doctype(?:[^[\]>"']|"[^"]*"|'[^']*'|\[(?:[^\]"']|"[^"]*"|'[^']*')*\])*>)*<(?:([\w.-]+):)?svg((?:\s[^>]*|\/)?)>/i;

/** Whether `text` is a drawing by its first element, in SVG's own namespace or none. The core reads the rest too. */
function isDrawing(text: string): boolean {
  const [whole, prefix, attributes = ""] = DRAWING.exec(text) ?? [];
  if (whole === undefined) {
    return false;
  }
  const given = new RegExp(`\\sxmlns${prefix === undefined ? "" : `:${prefix}`}\\s*=\\s*["']([^"']*)["']`).exec(attributes)?.[1];
  return given === undefined ? prefix === undefined : given === SVG;
}

/** The image type read from the bytes, never a name: png, jpg, gif, webp or svg (which the core cleans too). */
function extension(bytes: Uint8Array): string | null {
  if (startsWith(bytes, [0x89, ...ascii("PNG\r\n"), 0x1a, 0x0a])) {
    return "png";
  }
  if (startsWith(bytes, [0xff, 0xd8, 0xff])) {
    return "jpg";
  }
  if (startsWith(bytes, ascii("GIF87a")) || startsWith(bytes, ascii("GIF89a"))) {
    return "gif";
  }
  if (startsWith(bytes, ascii("RIFF")) && startsWith(bytes, ascii("WEBP"), 8)) {
    return "webp";
  }
  return isDrawing(new TextDecoder().decode(bytes)) ? "svg" : null;
}

/** The path a card names `bytes` by, `media/<sha256>.<ext>`; `notAnImage` or `tooLarge` as the core refuses. */
export async function mediaPath(bytes: Uint8Array): Promise<string> {
  const ext = extension(bytes);
  if (ext === null) {
    throw new CoreError({ kind: "notAnImage" });
  }
  if (bytes.length > MAX_MEDIA_BYTES) {
    throw tooLarge("image");
  }
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new Uint8Array(bytes)));
  const hex = [...digest].map((b) => b.toString(16).padStart(2, "0")).join("");
  return `media/${hex}.${ext}`;
}
